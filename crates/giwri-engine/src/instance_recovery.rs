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
use crate::exec_records::{
    ActivationResolutionFacts, Waking, WakingResultFacts, WakingResultRoutingFacts, misadmitted,
};
use crate::input_conflict::{InputConflictFacts, TerminalDisposition};
use crate::input_resolution::ResolvedInputSet;
use crate::invocation_record::InvocationValuesRecord;
use crate::join_decision_record::{
    JoinBranchEvidence, JoinDecisionOutcome, JoinDecisionRecord, JoinPathClosure,
};
use crate::provenance::{
    ActivationRecord, EffectiveConfigurationSnapshot, ExecutionContinuationRecord,
    GraphInstanceRecord, is_execution_segment_family,
};
use crate::publish::PublishAttempt;
use crate::record_encoding::RecordDecodeError;
use crate::reuse_decision::ReuseDecision;
use crate::runtime_resolution::{RuntimeResolution, RuntimeResolutionResult};
use crate::stdio_fragment::StdioFragment;
use crate::terminal_occurrence_record::TerminalOccurrenceRecord;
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
    invocation_values_record: Option<InvocationValuesRecord>,
    admission_capture_record: CaptureRecord,
    continuation: ExecutionContinuationId,
    segments: Vec<ContinuationSegment>,
    selected_records: Vec<RegisteredRecord>,
    activation_records: Vec<ActivationRecord>,
    loop_visits: Vec<crate::LoopVisitRecord>,
    route_decisions: Vec<crate::RouteDecisionRecord>,
    edge_obligations: Vec<crate::EdgeObligationRecord>,
    join_decisions: Vec<JoinDecisionRecord>,
    terminal_occurrences: Vec<TerminalOccurrenceRecord>,
    group_stops: Vec<crate::GroupStopRecord>,
    frontier: ExecutionFrontier,
}

struct BranchPins {
    graph_instance: RecordId,
    graph: GraphInstanceRecord,
    root: ExecutionContinuationRecord,
    invocation_values: Option<InvocationValuesRecord>,
    admission_capture: CaptureRecord,
}

struct SelectedControlRecords {
    loop_visits: Vec<crate::LoopVisitRecord>,
    route_decisions: Vec<crate::RouteDecisionRecord>,
    edge_obligations: Vec<crate::EdgeObligationRecord>,
    join_decisions: Vec<JoinDecisionRecord>,
    terminal_occurrences: Vec<TerminalOccurrenceRecord>,
    group_stops: Vec<crate::GroupStopRecord>,
    admission_decisions: Vec<crate::AdmissionRecord>,
    resolution_facts: Vec<ActivationResolutionFacts>,
    waking_results: Vec<WakingResultRoutingFacts>,
    reuse_decisions: Vec<ReuseDecision>,
    terminal_dispositions: Vec<TerminalDisposition>,
    capture_records: Vec<CaptureRecord>,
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

    /// The root's validated typed-invocation pin, when the effective
    /// configuration carries invocation arguments.
    #[must_use]
    pub const fn invocation_values_record(&self) -> Option<&InvocationValuesRecord> {
        self.invocation_values_record.as_ref()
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

    /// Fail-fast group stops written within the selected lineage, in canonical
    /// record order. A sibling's stop shares the causal key but is never here.
    ///
    /// Scheduling does not honour these yet, so a caller that would launch work
    /// must refuse a branch that carries any.
    #[must_use]
    pub fn group_stops(&self) -> &[crate::GroupStopRecord] {
        &self.group_stops
    }

    /// Bounded-cycle visits in the selected lineage, in canonical record order.
    #[must_use]
    pub fn loop_visits(&self) -> &[crate::LoopVisitRecord] {
        &self.loop_visits
    }

    /// The unique recorded visit for one causal cycle coordinate, if present.
    ///
    /// UUIDs and timestamps do not elect among duplicate claims for the same
    /// `(continuation, entry, ordinal)`; such a branch is divergent and must
    /// be reconciled before execution continues.
    ///
    /// # Errors
    ///
    /// Returns [`RecoveryFailure::InvalidBranch`] when multiple durable visits
    /// claim the requested causal key.
    pub fn loop_visit_for(
        &self,
        key: &crate::LoopVisitKey,
    ) -> Result<Option<&crate::LoopVisitRecord>, RecoveryFailure> {
        let mut matching = self
            .loop_visits
            .iter()
            .filter(|visit| visit.causal_key() == *key);
        let Some(first) = matching.next() else {
            return Ok(None);
        };
        if let Some(rival) = matching.next() {
            return Err(invalid_branch(format!(
                "LoopVisit key for scope continuation {}, cycle entry '{}' at ordinal {} has competing claims {} and {}",
                key.scope_continuation(),
                key.cycle_entry(),
                key.ordinal(),
                first.id(),
                rival.id()
            )));
        }
        Ok(Some(first))
    }

    /// Immutable scheduler decisions in the selected lineage.
    #[must_use]
    pub fn route_decisions(&self) -> &[crate::RouteDecisionRecord] {
        &self.route_decisions
    }

    /// The already-finalized routing choice for one causal source key, if the
    /// selected lineage contains it. A coordinator uses this before any
    /// predicate evaluation so replay preserves the immutable admitted edge
    /// set. Multiple records under the same key are reported as divergence;
    /// identity order never elects a winner.
    ///
    /// # Errors
    ///
    /// Returns [`RecoveryFailure::InvalidBranch`] when more than one durable
    /// decision claims the requested causal key.
    pub fn route_decision_for(
        &self,
        key: &crate::RouteDecisionKey,
    ) -> Result<Option<&crate::RouteDecisionRecord>, RecoveryFailure> {
        let mut matching = self
            .route_decisions
            .iter()
            .filter(|decision| decision.causal_key() == *key);
        let Some(first) = matching.next() else {
            return Ok(None);
        };
        if let Some(rival) = matching.next() {
            return Err(invalid_branch(format!(
                "RouteDecision key for Activation {} at '{}' has competing claims {} and {}",
                key.source_activation(),
                key.route_site(),
                first.id(),
                rival.id()
            )));
        }
        Ok(Some(first))
    }

    /// The selected lineage's typed path obligations, in canonical record
    /// identity order.
    #[must_use]
    pub fn edge_obligations(&self) -> &[crate::EdgeObligationRecord] {
        &self.edge_obligations
    }

    /// Cohort-scoped joins in the selected lineage.
    #[must_use]
    pub fn join_decisions(&self) -> &[JoinDecisionRecord] {
        &self.join_decisions
    }

    /// Closed path outcomes in the selected lineage.
    #[must_use]
    pub fn terminal_occurrences(&self) -> &[TerminalOccurrenceRecord] {
        &self.terminal_occurrences
    }

    /// Obligations in this selected lineage that no Activation has claimed.
    /// This is a reconstruction primitive, not by itself a dispatch-ready
    /// queue: a coordinator must still apply join, visit-budget, and path
    /// closure facts before admitting work. A missing or ambiguous physical
    /// result remains on its already-claimed Activation.
    pub fn unclaimed_edge_obligations(&self) -> impl Iterator<Item = &crate::EdgeObligationRecord> {
        unclaimed_edge_obligations(&self.edge_obligations, &self.activation_records)
    }

    /// The selected branch's composed Activation lifecycle projection.
    #[must_use]
    pub const fn frontier(&self) -> &ExecutionFrontier {
        &self.frontier
    }
}

fn unclaimed_edge_obligations<'a>(
    obligations: &'a [crate::EdgeObligationRecord],
    activations: &'a [ActivationRecord],
) -> impl Iterator<Item = &'a crate::EdgeObligationRecord> + 'a {
    obligations.iter().filter(|obligation| {
        !activations
            .iter()
            .any(|activation| activation.obligations().contains(&obligation.id()))
    })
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
    // Every child has exactly one parent. A cycle reachable from the unique
    // parentless root would give one member two parents, so only disconnected
    // cycles are possible; the final member-count check refuses those.
    let mut visited = HashSet::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        let _ = visited.insert(id);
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
    // `continuations_from_snapshot` already enforced unique, ordered
    // admission IDs; ownership may insert each admitted ID only once.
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
    // BranchOwnership decoded every Activation from this same registry
    // snapshot while building the ownership index. Reuse those typed records
    // for the selected branch rather than loading and decoding the same
    // immutable bodies a second time.
    let activation_records = selected_records
        .iter()
        .filter(|registered| registered.kind() == RecordKind::Activation)
        .map(|registered| {
            let activation = ActivationId::from_uuid(registered.id().as_uuid())
                .expect("an Activation record identity is an ActivationId");
            ownership
                .activation_records
                .get(&activation)
                .expect("BranchOwnership decoded every Activation in the snapshot")
                .clone()
        })
        .collect::<Vec<_>>();
    let control = decode_selected_control_records(content, &selected_records, &ownership)?;
    validate_selected_substitution_outcomes(&control, &ownership.resolution_facts)?;
    validate_selected_attempt_outcomes(&control)?;
    validate_selected_group_stops(&control.group_stops, &member_ids, &continuations)?;
    if pins.graph.is_consumer_declared() {
        validate_consumer_lineage(&activation_records, &control, &continuations)?;
    } else {
        validate_recovered_control_lineage(
            &activation_records,
            &control,
            &continuations,
            pins.invocation_values
                .as_ref()
                .map(InvocationValuesRecord::id),
            &ownership,
        )?;
    }

    let branch_history = SelectedHistory {
        content,
        admissions: &selected_records,
    };
    let branch_frontier = frontier(state, &branch_history)?;

    Ok(BranchRecovery {
        graph_instance: pins.graph_instance,
        graph_instance_record: pins.graph,
        root_continuation_record: pins.root,
        invocation_values_record: pins.invocation_values,
        admission_capture_record: pins.admission_capture,
        continuation,
        segments,
        selected_records,
        activation_records,
        loop_visits: control.loop_visits,
        route_decisions: control.route_decisions,
        edge_obligations: control.edge_obligations,
        join_decisions: control.join_decisions,
        terminal_occurrences: control.terminal_occurrences,
        group_stops: control.group_stops,
        frontier: branch_frontier,
    })
}

/// The lineage law of a consumer-declared branch: every admitted Activation
/// and its `AdmissionDecision` name each other; no two decisions claim one
/// causal key (a different body is a divergent claim, the same body a second
/// occurrence of one admission); every visit is schema 2, minted by exactly
/// the decision that names it, and each later visit follows its immediate
/// prior visit through an `again` decision. No producer-routed control family
/// may appear in such a branch.
fn validate_consumer_lineage(
    activations: &[ActivationRecord],
    control: &SelectedControlRecords,
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<(), RecoveryFailure> {
    if !control.route_decisions.is_empty()
        || !control.edge_obligations.is_empty()
        || !control.join_decisions.is_empty()
    {
        return Err(invalid_branch(
            "a consumer-declared branch holds producer-routed control records".to_owned(),
        ));
    }
    let decisions: HashMap<RecordId, &crate::AdmissionRecord> = control
        .admission_decisions
        .iter()
        .map(|decision| (decision.id(), decision))
        .collect();
    let mut keys: HashMap<&crate::AdmissionRecordKey, &crate::AdmissionRecord> = HashMap::new();
    for decision in &control.admission_decisions {
        if let Some(rival) = keys.insert(decision.key(), decision) {
            let claim = if rival.same_semantic_body_as(decision) {
                "a second occurrence of one admission"
            } else {
                "a divergent claim"
            };
            return Err(invalid_branch(format!(
                "AdmissionDecisions {} and {} for '{}' are {claim}",
                rival.id(),
                decision.id(),
                decision.key().consumer()
            )));
        }
    }
    let by_activation: HashMap<RecordId, &ActivationRecord> = activations
        .iter()
        .map(|activation| (activation.id(), activation))
        .collect();
    for decision in &control.admission_decisions {
        let admitted = by_activation
            .get(&decision.activation())
            .is_some_and(|activation| {
                activation.origin() == &crate::ActivationOrigin::Admission(decision.id())
                    && activation.continuation() == decision.owner()
                    && activation.summon() == decision.key().consumer()
            });
        if !admitted {
            return Err(invalid_branch(format!(
                "AdmissionDecision {} does not name the Activation it admits",
                decision.id()
            )));
        }
    }
    for activation in activations {
        if !matches!(activation.origin(), crate::ActivationOrigin::Admission(decision) if decisions.contains_key(decision))
        {
            return Err(invalid_branch(format!(
                "Activation {} of a consumer-declared branch has no AdmissionDecision",
                activation.id()
            )));
        }
    }
    let visits: HashMap<RecordId, &crate::LoopVisitRecord> = control
        .loop_visits
        .iter()
        .map(|visit| (visit.id(), visit))
        .collect();
    let mut visit_keys = HashSet::new();
    for visit in &control.loop_visits {
        let minted = control
            .admission_decisions
            .iter()
            .find(|decision| decision.visit() == Some(visit.id()));
        let follows = match (visit.previous(), minted) {
            (_, None) => false,
            (None, Some(decision)) => decision.kind() == crate::AdmissionKind::FirstVisit,
            (Some(previous), Some(decision)) => {
                decision.kind() == crate::AdmissionKind::Again
                    && previous.back_edge_decision() == decision.id()
                    && visits.get(&previous.visit()).is_some_and(|prior| {
                        prior.cycle_entry() == visit.cycle_entry()
                            && prior.scope_continuation() == visit.scope_continuation()
                            && prior.parent() == visit.parent()
                            && prior.budget() == visit.budget()
                            && prior.ordinal().checked_add(1) == Some(visit.ordinal())
                            && continuation_descends_from(
                                visit.continuation(),
                                prior.continuation(),
                                continuations,
                            )
                    })
            }
        };
        if visit.causal_key().is_legacy_unqualified()
            || !visit_keys.insert(visit.causal_key())
            || !follows
        {
            return Err(invalid_branch(format!(
                "LoopVisit {} is not minted by the admission that names it, in order",
                visit.id()
            )));
        }
    }
    Ok(())
}

/// Refuses recurrence histories whose visit chain cannot be replayed exactly.
///
/// A decoded record's typed references prove only that the referenced IDs have
/// the right family. Recovery also has to prove that each later visit follows
/// the immediately prior visit through the route decision that admitted the
/// back edge, and that no two records claim the same causal ordinal.
fn validate_loop_visit_chain(
    visits: &[crate::LoopVisitRecord],
    decisions: &[crate::RouteDecisionRecord],
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<(), RecoveryFailure> {
    let mut visits_by_id = HashMap::with_capacity(visits.len());
    let mut visits_by_key = HashMap::with_capacity(visits.len());
    for visit in visits {
        if !visit.causal_key().is_legacy_unqualified() {
            return Err(invalid_branch(format!(
                "LoopVisit {} uses schema-2 identity (root or parent-qualified), which this recovery path cannot yet validate",
                visit.id()
            )));
        }
        if visits_by_id.insert(visit.id(), visit).is_some() {
            return Err(invalid_branch(format!(
                "LoopVisit {} has more than one admitted body",
                visit.id()
            )));
        }
        if let Some(rival) = visits_by_key.insert(visit.causal_key(), visit) {
            return Err(invalid_branch(format!(
                "LoopVisit causal key for scope continuation {}, cycle entry '{}' at ordinal {} has competing claims {} and {}",
                visit.scope_continuation(),
                visit.cycle_entry(),
                visit.ordinal(),
                rival.id(),
                visit.id()
            )));
        }
    }
    let decisions_by_id: HashMap<_, _> = decisions
        .iter()
        .map(|decision| (decision.id(), decision))
        .collect();

    for visit in visits {
        let Some(previous) = visit.previous() else {
            // LoopVisitRecord::decode has already enforced that only ordinal
            // one can omit its predecessor. Recovery validates the chain of
            // typed records; it does not repeat that record-local invariant.
            continue;
        };
        let prior = visits_by_id.get(&previous.visit()).ok_or_else(|| {
            invalid_branch(format!(
                "LoopVisit {} references missing prior visit {}",
                visit.id(),
                previous.visit()
            ))
        })?;
        let decision = decisions_by_id
            .get(&previous.back_edge_decision())
            .ok_or_else(|| {
                invalid_branch(format!(
                    "LoopVisit {} references missing back-edge RouteDecision {}",
                    visit.id(),
                    previous.back_edge_decision()
                ))
            })?;
        let expected_ordinal = prior.ordinal().checked_add(1);
        if prior.scope_continuation() != visit.scope_continuation()
            || prior.cycle_entry() != visit.cycle_entry()
            || prior.budget() != visit.budget()
            || expected_ordinal != Some(visit.ordinal())
            || decision.continuation() != visit.continuation()
            || !continuation_descends_from(
                visit.continuation(),
                prior.continuation(),
                continuations,
            )
            || !continuation_descends_from(
                visit.continuation(),
                visit.scope_continuation(),
                continuations,
            )
            || decision.visit() != Some(prior.id())
            || !decision.requested_targets().contains(visit.cycle_entry())
            || !decision.admitted_targets().contains(visit.cycle_entry())
        {
            return Err(invalid_branch(format!(
                "LoopVisit {} does not follow prior visit {} through its admitted back-edge decision {}",
                visit.id(),
                prior.id(),
                decision.id()
            )));
        }
    }
    Ok(())
}

fn validate_activation_loop_visit_refs(
    activations: &[ActivationRecord],
    visits: &[crate::LoopVisitRecord],
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<(), RecoveryFailure> {
    let visits_by_id: HashMap<_, _> = visits.iter().map(|visit| (visit.id(), visit)).collect();
    for activation in activations {
        let Some(visit_id) = activation.loop_visit() else {
            continue;
        };
        let visit = visits_by_id.get(&visit_id).ok_or_else(|| {
            invalid_branch(format!(
                "Activation {} references missing LoopVisit {visit_id}",
                activation.id()
            ))
        })?;
        if !continuation_descends_from(
            activation.continuation(),
            visit.continuation(),
            continuations,
        ) {
            return Err(invalid_branch(format!(
                "Activation {} and its LoopVisit {visit_id} belong to different continuations",
                activation.id()
            )));
        }
    }
    Ok(())
}

fn validate_route_decision_lineage(
    activations: &[ActivationRecord],
    visits: &[crate::LoopVisitRecord],
    decisions: &[crate::RouteDecisionRecord],
    obligations: &[crate::EdgeObligationRecord],
    joins: &[JoinDecisionRecord],
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<(), RecoveryFailure> {
    let activations_by_id: HashMap<_, _> = activations
        .iter()
        .map(|activation| (activation.activation_id(), activation))
        .collect();
    let visits_by_id: HashMap<_, _> = visits.iter().map(|visit| (visit.id(), visit)).collect();
    let obligations_by_id: HashMap<_, _> = obligations
        .iter()
        .map(|obligation| (obligation.id(), obligation))
        .collect();
    let decisions_by_id: HashMap<_, _> = decisions
        .iter()
        .map(|decision| (decision.id(), decision))
        .collect();
    let mut decisions_by_key = HashMap::with_capacity(decisions.len());
    for decision in decisions {
        if let Some(rival) = decisions_by_key.insert(decision.causal_key(), decision) {
            let key = decision.causal_key();
            return Err(invalid_branch(format!(
                "RouteDecision key for Activation {} at '{}' has competing claims {} and {}",
                key.source_activation(),
                key.route_site(),
                rival.id(),
                decision.id()
            )));
        }
        let source = activations_by_id
            .get(&decision.source_activation())
            .ok_or_else(|| {
                invalid_branch(format!(
                    "RouteDecision {} references missing source Activation {}",
                    decision.id(),
                    decision.source_activation()
                ))
            })?;
        if source.summon() != decision.route_site()
            || source.loop_visit() != decision.visit()
            || !continuation_descends_from(
                decision.continuation(),
                source.continuation(),
                continuations,
            )
        {
            return Err(invalid_branch(format!(
                "RouteDecision {} does not follow its source Activation in the continuation lineage",
                decision.id()
            )));
        }
        validate_route_source_cohort(
            decision,
            source,
            &obligations_by_id,
            &decisions_by_id,
            joins,
            continuations,
        )?;
        if let Some(visit_id) = decision.visit() {
            let visit = visits_by_id.get(&visit_id).ok_or_else(|| {
                invalid_branch(format!(
                    "RouteDecision {} references missing LoopVisit {visit_id}",
                    decision.id()
                ))
            })?;
            if !continuation_descends_from(
                decision.continuation(),
                visit.continuation(),
                continuations,
            ) {
                return Err(invalid_branch(format!(
                    "RouteDecision {} is outside LoopVisit {}'s continuation lineage",
                    decision.id(),
                    visit.id()
                )));
            }
        }
    }
    for obligation in obligations {
        validate_route_obligation_cohort(obligation, &decisions_by_id)?;
    }
    validate_unique_route_obligation_targets(obligations)?;
    Ok(())
}

fn validate_unique_route_obligation_targets(
    obligations: &[crate::EdgeObligationRecord],
) -> Result<(), RecoveryFailure> {
    let mut route_targets = HashSet::new();
    for obligation in obligations {
        let crate::EdgeObligationOrigin::RouteDecision { decision } = obligation.origin() else {
            continue;
        };
        if !route_targets.insert((decision, obligation.target().clone())) {
            return Err(invalid_branch(format!(
                "RouteDecision {decision} admits competing EdgeObligations for target '{}'",
                obligation.target()
            )));
        }
    }
    Ok(())
}

struct JoinLineageRecords<'a> {
    activations: &'a [ActivationRecord],
    route_decisions: &'a [crate::RouteDecisionRecord],
    obligations: &'a [crate::EdgeObligationRecord],
    joins: &'a [JoinDecisionRecord],
    occurrences: &'a [TerminalOccurrenceRecord],
    resolutions: &'a [ActivationResolutionFacts],
    dispositions: &'a [TerminalDisposition],
    captures: &'a [CaptureRecord],
}

fn validate_recovered_control_lineage(
    activations: &[ActivationRecord],
    control: &SelectedControlRecords,
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
    invocation_values: Option<RecordId>,
    ownership: &BranchOwnership,
) -> Result<(), RecoveryFailure> {
    validate_loop_visit_chain(
        &control.loop_visits,
        &control.route_decisions,
        continuations,
    )?;
    validate_activation_loop_visit_refs(activations, &control.loop_visits, continuations)?;
    validate_route_decision_lineage(
        activations,
        &control.loop_visits,
        &control.route_decisions,
        &control.edge_obligations,
        &control.join_decisions,
        continuations,
    )?;
    validate_route_fact_ownership(&control.route_decisions, invocation_values, ownership)?;
    validate_join_decision_lineage(
        &JoinLineageRecords {
            activations,
            route_decisions: &control.route_decisions,
            obligations: &control.edge_obligations,
            joins: &control.join_decisions,
            occurrences: &control.terminal_occurrences,
            resolutions: &control.resolution_facts,
            dispositions: &control.terminal_dispositions,
            captures: &control.capture_records,
        },
        continuations,
    )
}

fn terminal_join_source_matches(
    source: &ActivationRecord,
    expected_source: &giwri_grammar::Name,
    expected_visit: Option<RecordId>,
) -> bool {
    source.summon() == expected_source && source.loop_visit() == expected_visit
}

#[expect(
    clippy::too_many_lines,
    reason = "validating a JoinDecision requires one coherent cross-record lineage and all closure branches"
)]
fn validate_join_decision_lineage(
    records: &JoinLineageRecords<'_>,
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<(), RecoveryFailure> {
    let JoinLineageRecords {
        activations,
        route_decisions,
        obligations,
        joins,
        occurrences,
        resolutions,
        dispositions,
        captures,
    } = *records;
    let activations_by_id: HashMap<_, _> = activations
        .iter()
        .map(|activation| (activation.activation_id(), activation))
        .collect();
    let routes_by_id: HashMap<_, _> = route_decisions
        .iter()
        .map(|decision| (decision.id(), decision))
        .collect();
    let obligations_by_id: HashMap<_, _> = obligations
        .iter()
        .map(|obligation| (obligation.id(), obligation))
        .collect();
    let resolutions_by_id: HashMap<_, _> = resolutions
        .iter()
        .map(|resolution| (resolution.id(), resolution))
        .collect();
    let dispositions_by_id: HashMap<_, _> = dispositions
        .iter()
        .map(|disposition| (disposition.id(), disposition))
        .collect();
    let captures_by_id: HashMap<_, _> = captures
        .iter()
        .map(|capture| (capture.id(), capture))
        .collect();
    let mut join_keys = HashSet::new();

    for join in joins {
        if !join_keys.insert(join.causal_key()) {
            return Err(invalid_branch(format!(
                "multiple JoinDecisions claim the same causal join key for {}",
                join.join_summon()
            )));
        }
        let fork = routes_by_id.get(&join.cohort()).ok_or_else(|| {
            invalid_branch(format!(
                "JoinDecision {} references missing fork RouteDecision {}",
                join.id(),
                join.cohort()
            ))
        })?;
        if fork.admitted_targets().len() < 2
            || fork.visit() != join.visit()
            || !continuation_descends_from(join.continuation(), fork.continuation(), continuations)
        {
            return Err(invalid_branch(format!(
                "JoinDecision {} does not belong to its fork RouteDecision's visit and continuation",
                join.id()
            )));
        }

        let mut joined_obligations = Vec::new();
        let mut blocked_obligations = Vec::new();
        for branch in join.required_branches() {
            let fork_obligation = obligations_by_id
                .get(&branch.fork_obligation())
                .ok_or_else(|| {
                    invalid_branch(format!(
                        "JoinDecision {} references missing fork EdgeObligation {}",
                        join.id(),
                        branch.fork_obligation()
                    ))
                })?;
            let direct_join_edge = branch.join_obligation() == Some(fork_obligation.id())
                && fork_obligation.target() == join.join_summon()
                && fork_obligation.source() == Some(branch.expected_source());
            if !matches!(
                fork_obligation.origin(),
                crate::EdgeObligationOrigin::RouteDecision { decision }
                    if decision == fork.id()
            ) || (!direct_join_edge && fork_obligation.target() != branch.expected_source())
                || fork_obligation.cohort() != Some(join.cohort())
                || fork_obligation.visit() != join.visit()
            {
                return Err(invalid_branch(format!(
                    "JoinDecision {} branch {} is not one of its fork's admitted paths",
                    join.id(),
                    branch.fork_obligation()
                )));
            }

            let mut join_edge_source_decision = None;
            if let Some(join_edge_id) = branch.join_obligation() {
                let join_edge = obligations_by_id.get(&join_edge_id).ok_or_else(|| {
                    invalid_branch(format!(
                        "JoinDecision {} references missing join EdgeObligation {join_edge_id}",
                        join.id()
                    ))
                })?;
                let source_decision = match join_edge.origin() {
                    crate::EdgeObligationOrigin::RouteDecision { decision } => {
                        routes_by_id.get(&decision).copied().ok_or_else(|| {
                            invalid_branch(format!(
                                "JoinDecision {} branch edge references missing RouteDecision {decision}",
                                join.id()
                            ))
                        })?
                    }
                    crate::EdgeObligationOrigin::InitialEntry { .. } => {
                        return Err(invalid_branch(format!(
                            "JoinDecision {} branch edge unexpectedly comes from an initial entry",
                            join.id()
                        )));
                    }
                };
                if join_edge.source() != Some(branch.expected_source())
                    || join_edge.target() != join.join_summon()
                    || join_edge.cohort() != Some(join.cohort())
                    || join_edge.visit() != join.visit()
                    || source_decision.route_site() != branch.expected_source()
                    || !source_decision
                        .admitted_targets()
                        .contains(join.join_summon())
                    || !continuation_descends_from(
                        join.continuation(),
                        join_edge.continuation(),
                        continuations,
                    )
                {
                    return Err(invalid_branch(format!(
                        "JoinDecision {} branch edge does not reach its join from the expected source",
                        join.id()
                    )));
                }
                join_edge_source_decision = Some(source_decision);
                joined_obligations.push(join_edge_id);
                if matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }) {
                    blocked_obligations.push(join_edge_id);
                }
            }

            match branch.evidence() {
                JoinBranchEvidence::Satisfied { fate } => {
                    let source_decision = join_edge_source_decision
                        .expect("a satisfied join edge was resolved to its RouteDecision above");
                    if source_decision.terminal_fate() != fate {
                        return Err(invalid_branch(format!(
                            "JoinDecision {} satisfied branch fate differs from its source RouteDecision",
                            join.id()
                        )));
                    }
                    let fate_activation = resolutions_by_id
                        .get(&fate)
                        .map(|resolution| resolution.activation())
                        .or_else(|| {
                            captures_by_id
                                .get(&fate)
                                .and_then(|capture| boundary_activation(capture))
                        });
                    if fate_activation != Some(source_decision.source_activation()) {
                        return Err(invalid_branch(format!(
                            "JoinDecision {} satisfied branch fate belongs to another Activation",
                            join.id()
                        )));
                    }
                }
                JoinBranchEvidence::Closed { cause } => match cause {
                    JoinPathClosure::RouteDecision { decision } => {
                        let closing_route = routes_by_id.get(&decision).ok_or_else(|| {
                            invalid_branch(format!(
                                "JoinDecision {} references missing closing RouteDecision {decision}",
                                join.id()
                            ))
                        })?;
                        let source = activations_by_id
                            .get(&closing_route.source_activation())
                            .ok_or_else(|| {
                                invalid_branch(format!(
                                    "JoinDecision {} closing RouteDecision lacks its Activation",
                                    join.id()
                                ))
                            })?;
                        if source.summon() != branch.expected_source()
                            || closing_route
                                .admitted_targets()
                                .contains(join.join_summon())
                            || source.loop_visit() != join.visit()
                        {
                            return Err(invalid_branch(format!(
                                "JoinDecision {} closing RouteDecision does not close the expected branch",
                                join.id()
                            )));
                        }
                    }
                    JoinPathClosure::TerminalDisposition { disposition } => {
                        let terminal = dispositions_by_id.get(&disposition).ok_or_else(|| {
                            invalid_branch(format!(
                                "JoinDecision {} references missing TerminalDisposition {disposition}",
                                join.id()
                            ))
                        })?;
                        let source =
                            activations_by_id
                                .get(&terminal.activation())
                                .ok_or_else(|| {
                                    invalid_branch(format!(
                                        "JoinDecision {} terminal branch lacks its Activation",
                                        join.id()
                                    ))
                                })?;
                        if !terminal_join_source_matches(
                            source,
                            branch.expected_source(),
                            join.visit(),
                        ) {
                            return Err(invalid_branch(format!(
                                "JoinDecision {} terminal disposition does not close the expected branch",
                                join.id()
                            )));
                        }
                    }
                    JoinPathClosure::ResolvedTerminal { resolution } => {
                        let resolved = resolutions_by_id.get(&resolution).ok_or_else(|| {
                            invalid_branch(format!(
                                "JoinDecision {} references missing terminal ActivationResolution {resolution}",
                                join.id()
                            ))
                        })?;
                        let source =
                            activations_by_id
                                .get(&resolved.activation())
                                .ok_or_else(|| {
                                    invalid_branch(format!(
                                        "JoinDecision {} terminal resolution lacks its Activation",
                                        join.id()
                                    ))
                                })?;
                        if !terminal_join_source_matches(
                            source,
                            branch.expected_source(),
                            join.visit(),
                        ) {
                            return Err(invalid_branch(format!(
                                "JoinDecision {} terminal resolution does not close the expected branch",
                                join.id()
                            )));
                        }
                    }
                },
                JoinBranchEvidence::Blocked { .. } => {}
            }
        }

        match join.outcome() {
            JoinDecisionOutcome::Eligible { activation } => {
                let admitted = activations_by_id.get(activation).ok_or_else(|| {
                    invalid_branch(format!(
                        "eligible JoinDecision {} references missing Activation {activation}",
                        join.id()
                    ))
                })?;
                let mut stated = admitted.obligations().to_vec();
                joined_obligations.sort_by_key(ToString::to_string);
                stated.sort_by_key(ToString::to_string);
                if admitted.summon() != join.join_summon()
                    || admitted.loop_visit() != join.visit()
                    || joined_obligations != stated
                    || !continuation_descends_from(
                        admitted.continuation(),
                        join.continuation(),
                        continuations,
                    )
                {
                    return Err(invalid_branch(format!(
                        "eligible JoinDecision {} does not authorize its exact Activation",
                        join.id()
                    )));
                }
            }
            JoinDecisionOutcome::Skipped { .. } => {
                let mut blocked_obligations = blocked_obligations;
                let mut candidates: Vec<_> = activations
                    .iter()
                    .filter(|activation| {
                        activation.summon() == join.join_summon()
                            && activation.loop_visit() == join.visit()
                            && continuation_descends_from(
                                activation.continuation(),
                                join.continuation(),
                                continuations,
                            )
                    })
                    .collect();
                candidates.retain(|activation| {
                    let mut claimed = activation.obligations().to_vec();
                    let mut expected = blocked_obligations.clone();
                    claimed.sort_by_key(ToString::to_string);
                    expected.sort_by_key(ToString::to_string);
                    claimed == expected
                });
                if candidates.len() != 1 {
                    return Err(invalid_branch(format!(
                        "skipped JoinDecision {} does not identify exactly one skipped Activation",
                        join.id()
                    )));
                }
                blocked_obligations.sort_by_key(ToString::to_string);
                let mut stated = Vec::new();
                for occurrence in occurrences {
                    let crate::TerminalOccurrenceCause::BlockedJoin {
                        decision,
                        blocked_path,
                    } = occurrence.cause()
                    else {
                        continue;
                    };
                    if decision != join.id() {
                        continue;
                    }
                    // A BlockedJoin cause can only name an EdgeObligation
                    // token, and TerminalOccurrence validation requires that
                    // token to equal the path token. No other path variant can
                    // satisfy both typed identities.
                    let path = occurrence.path().token();
                    if occurrence.continuation() != join.continuation()
                        || occurrence.visit() != join.visit()
                        || occurrence.cohort() != Some(join.cohort())
                        || occurrence.category() != crate::TerminalOccurrenceCategory::Blocked
                        || blocked_path != path
                    {
                        return Err(invalid_branch(format!(
                            "skipped JoinDecision {} has an inconsistent blocked terminal occurrence",
                            join.id()
                        )));
                    }
                    stated.push(path);
                }
                stated.sort_by_key(ToString::to_string);
                if stated != blocked_obligations {
                    return Err(invalid_branch(format!(
                        "skipped JoinDecision {} lacks its exact blocked terminal occurrences",
                        join.id()
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_route_source_cohort(
    decision: &crate::RouteDecisionRecord,
    source: &ActivationRecord,
    obligations: &HashMap<RecordId, &crate::EdgeObligationRecord>,
    decisions: &HashMap<RecordId, &crate::RouteDecisionRecord>,
    joins: &[JoinDecisionRecord],
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<(), RecoveryFailure> {
    let mut source_cohort = None;
    for obligation_id in source.obligations() {
        let obligation = obligations.get(obligation_id).ok_or_else(|| {
            invalid_branch(format!(
                "RouteDecision {} source Activation {} claims missing EdgeObligation {obligation_id}",
                decision.id(),
                source.activation_id()
            ))
        })?;
        if source_cohort.is_some_and(|cohort| cohort != obligation.cohort()) {
            return Err(invalid_branch(format!(
                "RouteDecision {} source Activation {} combines obligations from different cohorts",
                decision.id(),
                source.activation_id()
            )));
        }
        source_cohort = Some(obligation.cohort());
    }
    let source_cohort = source_cohort.flatten();
    let joined_activation = joins.iter().any(|join| {
        matches!(
            join.outcome(),
            JoinDecisionOutcome::Eligible { activation }
                if *activation == source.activation_id()
        )
    });
    let expected_cohort = if joined_activation {
        None
    } else {
        source_cohort
    };
    if decision.cohort() != expected_cohort {
        return Err(invalid_branch(format!(
            "RouteDecision {} does not preserve the incoming fork cohort of Activation {}",
            decision.id(),
            source.activation_id()
        )));
    }
    if let Some(cohort_id) = decision.cohort() {
        let cohort = decisions.get(&cohort_id).ok_or_else(|| {
            invalid_branch(format!(
                "RouteDecision {} references missing fork-cohort decision {cohort_id}",
                decision.id()
            ))
        })?;
        if cohort.admitted_targets().len() < 2
            || !continuation_descends_from(
                decision.continuation(),
                cohort.continuation(),
                continuations,
            )
        {
            return Err(invalid_branch(format!(
                "RouteDecision {} carries a fork cohort that does not authorize this visit and continuation",
                decision.id()
            )));
        }
    }
    Ok(())
}

fn validate_route_obligation_cohort(
    obligation: &crate::EdgeObligationRecord,
    decisions: &HashMap<RecordId, &crate::RouteDecisionRecord>,
) -> Result<(), RecoveryFailure> {
    // Initial-entry obligations are constructed and decoded with no cohort;
    // only routed obligations participate in fork-cohort lineage validation.
    let crate::EdgeObligationOrigin::RouteDecision {
        decision: decision_id,
    } = obligation.origin()
    else {
        return Ok(());
    };
    let decision = decisions.get(&decision_id).ok_or_else(|| {
        invalid_branch(format!(
            "EdgeObligation {} references missing RouteDecision {decision_id}",
            obligation.id()
        ))
    })?;
    let expected_cohort = if decision.admitted_targets().len() > 1 {
        Some(decision.id())
    } else {
        decision.cohort()
    };
    if obligation.source() != Some(decision.route_site())
        || !decision.admitted_targets().contains(obligation.target())
        || obligation.visit() != decision.visit()
        || obligation.cohort() != expected_cohort
    {
        return Err(invalid_branch(format!(
            "EdgeObligation {} does not preserve its RouteDecision's target, visit, and fork cohort",
            obligation.id()
        )));
    }
    Ok(())
}

fn validate_route_fact_ownership(
    decisions: &[crate::RouteDecisionRecord],
    invocation_values: Option<RecordId>,
    ownership: &BranchOwnership,
) -> Result<(), RecoveryFailure> {
    for decision in decisions {
        let source_activation = decision.source_activation();
        validate_route_reference_owner(
            decision.id(),
            decision.terminal_fate(),
            source_activation,
            "terminal fate",
            ownership,
        )?;
        if let Some(waking_result) = decision.waking_result() {
            validate_route_reference_owner(
                decision.id(),
                waking_result,
                source_activation,
                "governing WakingResult",
                ownership,
            )?;
        }
        for fact in decision.evaluated_facts() {
            let referenced = match fact {
                crate::EvaluatedRouteFact::TerminalDetail { source, .. } => Some(*source),
                crate::EvaluatedRouteFact::Attempt { waking_result } => Some(*waking_result),
                crate::EvaluatedRouteFact::Value(crate::RouteValueSelector::Invocation {
                    invocation_values: referenced,
                    ..
                }) => {
                    if Some(*referenced) != invocation_values {
                        return Err(invalid_branch(format!(
                            "RouteDecision {} selects invocation values outside its pinned GraphInstance",
                            decision.id()
                        )));
                    }
                    None
                }
                crate::EvaluatedRouteFact::Value(crate::RouteValueSelector::Resolution {
                    resolution,
                    ..
                }) => {
                    let fact = ownership.records.get(resolution).ok_or_else(|| {
                        invalid_branch(format!(
                            "RouteDecision {} selects missing ActivationResolution {resolution}",
                            decision.id()
                        ))
                    })?;
                    if fact.activation.is_none() {
                        return Err(invalid_branch(format!(
                            "RouteDecision {} selects ActivationResolution {resolution} without an Activation owner",
                            decision.id()
                        )));
                    }
                    None
                }
                crate::EvaluatedRouteFact::Disposition { .. }
                | crate::EvaluatedRouteFact::Value(crate::RouteValueSelector::Visit { .. }) => None,
            };
            if let Some(referenced) = referenced {
                validate_route_reference_owner(
                    decision.id(),
                    referenced,
                    source_activation,
                    "evaluated route fact",
                    ownership,
                )?;
            }
        }
    }
    Ok(())
}

fn validate_route_reference_owner(
    decision: RecordId,
    referenced: RecordId,
    expected_activation: ActivationId,
    description: &str,
    ownership: &BranchOwnership,
) -> Result<(), RecoveryFailure> {
    let fact = ownership.records.get(&referenced).ok_or_else(|| {
        invalid_branch(format!(
            "RouteDecision {decision} references missing {description} {referenced}"
        ))
    })?;
    if fact.activation != Some(expected_activation) {
        return Err(invalid_branch(format!(
            "RouteDecision {decision} references {description} {referenced} owned by a different Activation"
        )));
    }
    Ok(())
}

fn continuation_descends_from(
    descendant: RecordId,
    ancestor: RecordId,
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> bool {
    let mut current = Some(descendant);
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        current = continuations
            .get(&id)
            .and_then(ExecutionContinuationRecord::parent);
    }
    false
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
    let invocation_values =
        validate_root_invocation(content, admission_by_id, graph_instance, &graph, root)?;
    ensure_leaf(continuations, graph_instance, selected_continuation)?;
    Ok(BranchPins {
        graph_instance,
        graph,
        root: root.clone(),
        invocation_values,
        admission_capture,
    })
}

fn validate_root_invocation<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    admission_by_id: &HashMap<RecordId, RegisteredRecord>,
    graph_instance: RecordId,
    graph: &GraphInstanceRecord,
    root: &ExecutionContinuationRecord,
) -> Result<Option<InvocationValuesRecord>, RecoveryFailure> {
    let bytes = content
        .load(&graph.effective_configuration())
        .map_err(RecoveryFailure::Storage)?;
    let configuration = EffectiveConfigurationSnapshot::decode(&bytes).map_err(|error| {
        invalid_branch(format!(
            "GraphInstance {graph_instance} has invalid effective configuration: {error}"
        ))
    })?;
    let invocations = admission_by_id
        .values()
        .copied()
        .filter(|registered| registered.kind() == RecordKind::InvocationValues)
        .map(|registered| {
            decode_admitted_identity(
                content,
                registered,
                InvocationValuesRecord::decode,
                InvocationValuesRecord::id,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let matching: Vec<_> = invocations
        .iter()
        .filter(|invocation| invocation.graph_instance() == graph_instance)
        .collect();
    match (configuration.arguments(), matching.as_slice()) {
        (None, []) => Ok(None),
        (Some(_), [invocation])
            if invocation.continuation() == root.id()
                && invocation.matches_configuration(&configuration) =>
        {
            Ok(Some((*invocation).clone()))
        }
        _ => Err(invalid_branch(format!(
            "GraphInstance {graph_instance} must have exactly one matching root InvocationValues fact for a typed configuration, and none for a legacy configuration"
        ))),
    }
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
    edge_obligations: HashMap<RecordId, crate::EdgeObligationRecord>,
    waking_record: HashMap<WakingId, (RecordId, RecordId, ActivationId)>,
    runtime_owner: HashMap<RecordId, RecordId>,
    resolution_facts: HashMap<RecordId, ActivationResolutionFacts>,
    /// The typed bodies of the families recovery validates on the selected
    /// branch, decoded once here and reused rather than read a second time.
    waking_results: HashMap<RecordId, WakingResultRoutingFacts>,
    reuse_decisions: HashMap<RecordId, ReuseDecision>,
    admission_decisions: HashMap<RecordId, crate::AdmissionRecord>,
    group_stops: HashMap<RecordId, crate::GroupStopRecord>,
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
        let continuations = continuations_from_snapshot(content, admissions)?;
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
            // An ActivationId is the UUID of its Activation RecordId. The
            // registry snapshot has already rejected duplicate admission IDs,
            // so a second origin record for this typed identity is impossible.
            let _ = ownership
                .activation_owner
                .insert(activation.activation_id(), owner);
            ownership
                .activation_records
                .insert(activation.activation_id(), activation.clone());
            let _ = ownership.records.insert(
                registered.id(),
                OwnerFact {
                    owner: Some(owner),
                    activation: Some(activation.activation_id()),
                    legacy_root_owner: false,
                    joined_record: activation.loop_visit(),
                    other_joined_record: None,
                },
            );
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
            let _ = ownership.records.insert(
                registered.id(),
                OwnerFact {
                    owner: Some(owner),
                    activation: Some(waking.activation()),
                    legacy_root_owner: false,
                    joined_record: Some(waking.resolved_input_set()),
                    other_joined_record: Some(waking.runtime_resolution_result()),
                },
            );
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
            let _ = ownership.records.insert(
                registered.id(),
                OwnerFact {
                    owner: Some(owner),
                    activation: None,
                    legacy_root_owner: false,
                    joined_record: None,
                    other_joined_record: None,
                },
            );
        }

        for registered in admissions.iter().copied() {
            if ownership.records.contains_key(&registered.id()) {
                continue;
            }
            let fact = match registered.kind() {
                RecordKind::LoopVisit => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        crate::LoopVisitRecord::decode,
                        crate::LoopVisitRecord::id,
                    )?;
                    let previous = value.previous();
                    OwnerFact {
                        owner: Some(value.continuation()),
                        activation: None,
                        legacy_root_owner: false,
                        joined_record: previous.map(crate::PreviousLoopVisit::visit),
                        other_joined_record: previous
                            .map(crate::PreviousLoopVisit::back_edge_decision),
                    }
                }
                RecordKind::RouteDecision => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        crate::RouteDecisionRecord::decode,
                        crate::RouteDecisionRecord::id,
                    )?;
                    OwnerFact {
                        owner: Some(value.continuation()),
                        activation: Some(value.source_activation()),
                        legacy_root_owner: false,
                        joined_record: Some(value.terminal_fate()),
                        other_joined_record: value.waking_result(),
                    }
                }
                RecordKind::EdgeObligation => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        crate::EdgeObligationRecord::decode,
                        crate::EdgeObligationRecord::id,
                    )?;
                    ownership
                        .edge_obligations
                        .insert(registered.id(), value.clone());
                    OwnerFact {
                        owner: Some(value.continuation()),
                        activation: None,
                        legacy_root_owner: false,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::JoinDecision => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        JoinDecisionRecord::decode,
                        JoinDecisionRecord::id,
                    )?;
                    let activation = match value.outcome() {
                        JoinDecisionOutcome::Eligible { activation } => Some(*activation),
                        JoinDecisionOutcome::Skipped { .. } => None,
                    };
                    OwnerFact {
                        owner: Some(value.continuation()),
                        activation,
                        legacy_root_owner: false,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::TerminalOccurrence => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        TerminalOccurrenceRecord::decode,
                        TerminalOccurrenceRecord::id,
                    )?;
                    OwnerFact {
                        owner: Some(value.continuation()),
                        activation: None,
                        legacy_root_owner: false,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::ResolvedInputSet => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        ResolvedInputSet::decode,
                        super::input_resolution::ResolvedInputSet::id,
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
                        super::input_conflict::InputConflictFacts::id,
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
                        super::reuse_decision::ReuseDecision::id,
                    )?;
                    let fact = OwnerFact {
                        owner: value.continuation().map(continuation_record_id),
                        activation: Some(value.activation()),
                        legacy_root_owner: true,
                        joined_record: None,
                        other_joined_record: None,
                    };
                    ownership.reuse_decisions.insert(registered.id(), value);
                    fact
                }
                RecordKind::ActivationResolution => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        ActivationResolutionFacts::decode,
                        super::exec_records::ActivationResolutionFacts::id,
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
                    ownership
                        .resolution_facts
                        .insert(registered.id(), value.clone());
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
                        super::input_conflict::TerminalDisposition::id,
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
                        WakingResultRoutingFacts::decode,
                        WakingResultRoutingFacts::id,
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
                    let fact = OwnerFact {
                        owner: joined.map(|(_, owner, _)| owner),
                        activation: Some(value.activation()),
                        legacy_root_owner: false,
                        joined_record: joined.map(|(id, _, _)| id),
                        other_joined_record: None,
                    };
                    ownership.waking_results.insert(registered.id(), value);
                    fact
                }
                RecordKind::RuntimeResolutionResult => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        RuntimeResolutionResult::decode,
                        super::runtime_resolution::RuntimeResolutionResult::id,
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
                        super::capture::CaptureRecord::id,
                    )?;
                    boundary_owner_fact(value.authority())
                }
                RecordKind::PublishAttempt => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        PublishAttempt::decode,
                        super::publish::PublishAttempt::id,
                    )?;
                    boundary_owner_fact(value.authority())
                }
                RecordKind::BoundaryFailure => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        BoundaryFailure::decode,
                        super::boundary_failure::BoundaryFailure::id,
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
                        super::stdio_fragment::StdioFragment::id,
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
                RecordKind::AdmissionDecision => {
                    let value = decode_consumer_fact(
                        content,
                        registered,
                        crate::AdmissionRecord::decode,
                        crate::AdmissionRecord::id,
                    )?;
                    // The writer places the decision in one lineage; the
                    // scope continuation in its key is what siblings share.
                    let fact = OwnerFact {
                        owner: Some(value.owner()),
                        activation: Some(execution_activation_id(value.activation())),
                        legacy_root_owner: false,
                        joined_record: Some(value.resolved_inputs()),
                        other_joined_record: value.visit(),
                    };
                    ownership.admission_decisions.insert(registered.id(), value);
                    fact
                }
                RecordKind::Exhaustion => {
                    let value = decode_consumer_fact(
                        content,
                        registered,
                        crate::ExhaustionRecord::decode,
                        crate::ExhaustionRecord::id,
                    )?;
                    OwnerFact {
                        owner: Some(value.continuation()),
                        activation: None,
                        legacy_root_owner: false,
                        joined_record: Some(value.final_visit()),
                        other_joined_record: None,
                    }
                }
                RecordKind::GroupResult => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        crate::GroupResultRecord::decode,
                        crate::GroupResultRecord::id,
                    )?;
                    OwnerFact {
                        owner: Some(value.owner()),
                        activation: None,
                        legacy_root_owner: false,
                        joined_record: value.key().scope_path().last().copied(),
                        other_joined_record: None,
                    }
                }
                RecordKind::MemberClaim => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        crate::MemberClaimRecord::decode,
                        crate::MemberClaimRecord::id,
                    )?;
                    OwnerFact {
                        owner: Some(value.owner()),
                        activation: Some(execution_activation_id(value.member())),
                        legacy_root_owner: false,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::GroupStop => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        crate::GroupStopRecord::decode,
                        crate::GroupStopRecord::id,
                    )?;
                    // The writer places the stop in one lineage. The scope
                    // continuation is the causal key siblings share, so it
                    // never decides membership.
                    let fact = OwnerFact {
                        owner: Some(value.continuation()),
                        activation: None,
                        legacy_root_owner: false,
                        joined_record: None,
                        other_joined_record: None,
                    };
                    ownership.group_stops.insert(registered.id(), value);
                    fact
                }
                // The first ownership passes inserted these three families.
                // Other families have no execution-segment owner fact.
                RecordKind::Activation
                | RecordKind::Waking
                | RecordKind::RuntimeResolution
                | RecordKind::Grimoire
                | RecordKind::RitualRevision
                | RecordKind::TetherResolution
                | RecordKind::Bloodline
                | RecordKind::BloodlineAdvance
                | RecordKind::GrimoireDerivation
                | RecordKind::GraphInstance
                | RecordKind::InvocationValues
                | RecordKind::ExecutionContinuation
                | RecordKind::ExpansionInstance
                | RecordKind::MappedOccurrence
                | RecordKind::Promotion
                | RecordKind::Interment
                | RecordKind::Resurrection => continue,
            };
            // `continuations_from_snapshot` rejected duplicate admission IDs
            // before ownership was built. Earlier passes consumed their own
            // disjoint families; this pass skips every ID they inserted.
            let _ = ownership.records.insert(registered.id(), fact);
        }

        let mut claimed_obligations = HashSet::new();
        for activation in ownership.activation_records.values() {
            for obligation_id in activation.obligations() {
                let obligation =
                    ownership
                        .edge_obligations
                        .get(obligation_id)
                        .ok_or_else(|| {
                            invalid_branch(format!(
                                "Activation {} claims missing EdgeObligation {obligation_id}",
                                activation.id()
                            ))
                        })?;
                if !continuation_descends_from(
                    activation.continuation(),
                    obligation.continuation(),
                    &continuations,
                ) || obligation.target() != activation.summon()
                {
                    return Err(invalid_branch(format!(
                        "Activation {} does not match claimed EdgeObligation {obligation_id}",
                        activation.id()
                    )));
                }
                if !claimed_obligations.insert(*obligation_id) {
                    return Err(invalid_branch(format!(
                        "EdgeObligation {obligation_id} is claimed by more than one Activation"
                    )));
                }
            }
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

// clone-accepted: the signature is shared with decode_consumer_fact, which wraps this function and only remaps its failure.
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

/// A consumer-declared control fact, or the refusal that it cannot be
/// recovered: an undecodable 0.6 fact is a broken lineage, not one family's
/// unreadable body to skip.
// clone-accepted: the same decode signature as decode_admitted_identity, which this delegates to.
fn decode_consumer_fact<P, T>(
    content: &ContentStore<P>,
    registered: RegisteredRecord,
    decode: impl FnOnce(&[u8]) -> Result<T, RecordDecodeError>,
    identity: impl FnOnce(&T) -> RecordId,
) -> Result<T, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    decode_admitted_identity(content, registered, decode, identity).map_err(|failure| match failure
    {
        RecoveryFailure::Undecodable { record, cause } => invalid_branch(format!(
            "admitted {} {record} cannot be recovered: {cause}",
            record.kind()
        )),
        other => other,
    })
}

fn decode_selected_family<P, T>(
    content: &ContentStore<P>,
    selected: &[RegisteredRecord],
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
    identity: impl Fn(&T) -> RecordId,
) -> Result<Vec<T>, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    selected
        .iter()
        .copied()
        .filter(|registered| registered.kind() == kind)
        .map(|registered| decode_admitted_identity(content, registered, &decode, &identity))
        .collect()
}

/// The selected records of one family, as `BranchOwnership` already decoded
/// them from this same registry snapshot.
fn decoded_by_ownership<T: Clone>(
    selected: &[RegisteredRecord],
    kind: RecordKind,
    decoded: &HashMap<RecordId, T>,
) -> Vec<T> {
    selected
        .iter()
        .filter(|registered| registered.kind() == kind)
        .map(|registered| {
            decoded
                .get(&registered.id())
                .expect("BranchOwnership decoded every admitted record of this family")
                .clone()
        })
        .collect()
}

fn decode_selected_control_records<P>(
    content: &ContentStore<P>,
    selected: &[RegisteredRecord],
    ownership: &BranchOwnership,
) -> Result<SelectedControlRecords, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    Ok(SelectedControlRecords {
        loop_visits: decode_selected_family(
            content,
            selected,
            RecordKind::LoopVisit,
            crate::LoopVisitRecord::decode,
            crate::LoopVisitRecord::id,
        )?,
        route_decisions: decode_selected_family(
            content,
            selected,
            RecordKind::RouteDecision,
            crate::RouteDecisionRecord::decode,
            crate::RouteDecisionRecord::id,
        )?,
        edge_obligations: decode_selected_family(
            content,
            selected,
            RecordKind::EdgeObligation,
            crate::EdgeObligationRecord::decode,
            crate::EdgeObligationRecord::id,
        )?,
        join_decisions: decode_selected_family(
            content,
            selected,
            RecordKind::JoinDecision,
            JoinDecisionRecord::decode,
            JoinDecisionRecord::id,
        )?,
        terminal_occurrences: decode_selected_family(
            content,
            selected,
            RecordKind::TerminalOccurrence,
            TerminalOccurrenceRecord::decode,
            TerminalOccurrenceRecord::id,
        )?,
        group_stops: decoded_by_ownership(selected, RecordKind::GroupStop, &ownership.group_stops),
        admission_decisions: decoded_by_ownership(
            selected,
            RecordKind::AdmissionDecision,
            &ownership.admission_decisions,
        ),
        resolution_facts: decode_selected_family(
            content,
            selected,
            RecordKind::ActivationResolution,
            ActivationResolutionFacts::decode,
            ActivationResolutionFacts::id,
        )?,
        waking_results: decoded_by_ownership(
            selected,
            RecordKind::WakingResult,
            &ownership.waking_results,
        ),
        reuse_decisions: decoded_by_ownership(
            selected,
            RecordKind::ReuseDecision,
            &ownership.reuse_decisions,
        ),
        terminal_dispositions: decode_selected_family(
            content,
            selected,
            RecordKind::TerminalDisposition,
            TerminalDisposition::decode,
            TerminalDisposition::id,
        )?,
        capture_records: decode_selected_family(
            content,
            selected,
            RecordKind::Capture,
            CaptureRecord::decode,
            CaptureRecord::id,
        )?,
    })
}

/// Validates that every selected group stop names an occurrence of its own
/// lineage: its scope continuation is the writer or an ancestor of it, and each
/// loop visit and anchor fact it names is a member of the selected branch.
fn validate_selected_group_stops(
    stops: &[crate::GroupStopRecord],
    members: &HashSet<RecordId>,
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<(), RecoveryFailure> {
    for stop in stops {
        let key = stop.key();
        if !continuation_descends_from(stop.continuation(), key.scope_continuation(), continuations)
        {
            return Err(invalid_branch(format!(
                "GroupStop {} names scope continuation {}, which is not in the lineage of its writer {}",
                stop.id(),
                key.scope_continuation(),
                stop.continuation()
            )));
        }
        if let Some(missing) = key
            .scope_path()
            .iter()
            .chain(key.anchors())
            .find(|fact| !members.contains(fact))
        {
            return Err(invalid_branch(format!(
                "GroupStop {} names {missing}, which is outside the selected lineage",
                stop.id()
            )));
        }
    }
    Ok(())
}

/// Validates outcome provenance only for substitution groups in this branch.
/// Source facts are drawn from the full snapshot because a legitimate source
/// can live outside the selected continuation lineage.
fn validate_selected_substitution_outcomes(
    selected: &SelectedControlRecords,
    all_resolutions: &HashMap<RecordId, ActivationResolutionFacts>,
) -> Result<(), RecoveryFailure> {
    let hits: HashSet<_> = selected
        .reuse_decisions
        .iter()
        .filter_map(|decision| {
            decision
                .answer()
                .source()
                .map(|source| (source, decision.activation()))
        })
        .collect();
    for facts in &selected.resolution_facts {
        let Some(source) = facts.basis().source() else {
            continue;
        };
        if !hits.contains(&(source, facts.activation())) {
            if facts.outcome().is_some() {
                return Err(invalid_branch(format!(
                    "ActivationResolution {} has a selected outcome but no matching admitted hit decision",
                    facts.id()
                )));
            }
            continue;
        }
        let Some(source_facts) = all_resolutions.get(&source) else {
            // Schema-1 substitutions predate project-wide source provenance
            // and remain recoverable when the historical source is absent.
            if facts.outcome().is_some() {
                return Err(invalid_branch(format!(
                    "ActivationResolution {} has no admitted source {source} for its selected outcome",
                    facts.id()
                )));
            }
            continue;
        };
        if source_facts.outcome() != facts.outcome() {
            return Err(invalid_branch(format!(
                "ActivationResolution {} changes selected outcome from source {source}",
                facts.id()
            )));
        }
        if facts.outcome().is_some() {
            return Err(invalid_branch(format!(
                "ActivationResolution {} substitutes an outcome without recorded selector and exit-code evidence",
                facts.id()
            )));
        }
    }
    Ok(())
}

/// Checks schema-3 attempt resolutions against `WakingResult`s selected into
/// this branch, preserving sibling-lineage isolation.
fn validate_selected_attempt_outcomes(
    selected: &SelectedControlRecords,
) -> Result<(), RecoveryFailure> {
    let mut waking_results: HashMap<WakingId, Vec<&WakingResultRoutingFacts>> = HashMap::new();
    for result in &selected.waking_results {
        waking_results
            .entry(result.waking())
            .or_default()
            .push(result);
    }
    for resolution in &selected.resolution_facts {
        let Some(selection) = resolution.outcome_selection() else {
            // Schemas 1 and 2 have no typed selector evidence and retain their
            // historical recovery behavior.
            continue;
        };
        let Some(waking) = resolution.basis().waking() else {
            // Substitutions are validated against their source resolution in
            // `validate_selected_substitution_outcomes`.
            continue;
        };
        let results = waking_results.get(&waking).ok_or_else(|| {
            invalid_branch(format!(
                "ActivationResolution {} has selection evidence but no admitted WakingResult for Waking {waking}",
                resolution.id()
            ))
        })?;
        if results.len() != 1 {
            return Err(invalid_branch(format!(
                "ActivationResolution {} has selection evidence but Waking {waking} has {} admitted WakingResults",
                resolution.id(),
                results.len()
            )));
        }
        let result = &results[0];
        if result.activation() != resolution.activation() {
            return Err(invalid_branch(format!(
                "ActivationResolution {} names Activation {}, but its WakingResult names {}",
                resolution.id(),
                resolution.activation(),
                result.activation()
            )));
        }
        let crate::terminal::RecordedAttempt::Exited(exit_code) = result.attempt() else {
            return Err(invalid_branch(format!(
                "ActivationResolution {} selects an outcome but WakingResult {} is not a physical exit",
                resolution.id(),
                result.id()
            )));
        };
        if result.classification().disposition() != giwri_domain::Disposition::Resolved {
            return Err(invalid_branch(format!(
                "ActivationResolution {} selects an outcome but WakingResult {} is not resolved",
                resolution.id(),
                result.id()
            )));
        }
        match selection {
            crate::OutcomeSelectionEvidence::Exit {
                exit_code: selected,
            } if selected != exit_code => {
                return Err(invalid_branch(format!(
                    "ActivationResolution {} records selected exit code {selected}, but WakingResult {} records {exit_code}",
                    resolution.id(),
                    result.id()
                )));
            }
            crate::OutcomeSelectionEvidence::Value if exit_code != 0 => {
                return Err(invalid_branch(format!(
                    "value-selected ActivationResolution {} requires exit code 0, but WakingResult {} records {exit_code}",
                    resolution.id(),
                    result.id()
                )));
            }
            crate::OutcomeSelectionEvidence::Exit { .. }
            | crate::OutcomeSelectionEvidence::Value => {}
        }
    }
    Ok(())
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
    // These IDs came from the verified snapshot. Direct owners and Activation
    // joins were checked above; legacy root members were checked when added.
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

fn execution_activation_id(record: RecordId) -> ActivationId {
    ActivationId::from_uuid(record.as_uuid())
        .expect("a typed Activation reference is a UUIDv7 ActivationId")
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
            super::provenance::ActivationRecord::id,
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
#[path = "instance_recovery/tests.rs"]
mod tests;
