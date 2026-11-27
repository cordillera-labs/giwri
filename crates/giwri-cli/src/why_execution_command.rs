//! `giwri why waking|activation|input-conflict`: causal explanation over
//! recorded execution facts, and nothing else.
//!
//! The static half of the `why` family ([`crate::why_command`]) explains a
//! validated graph. This half explains what actually happened, and the
//! difference is the whole point: every claim rendered here traces to a
//! decoded record body, or to the frontier classification
//! [`giwri_engine::reconstruct`] derives from those same bodies. Nothing here
//! re-executes anything, inspects a filesystem, or re-elaborates a definition
//! — an explanation that consulted the current Ritual document could describe
//! an attempt under a policy it never ran beneath.
//!
//! # Reading is the ordinary read
//!
//! The bodies are read through [`giwri_engine::recorded_family`], which is the
//! same enumerate-and-decode restart itself is built out of, and each family
//! is turned back into a value by the decoder that sits beside its own
//! encoder. The frontier row an Activation sits on is
//! [`giwri_engine::FrontierState`], reconstructed rather than re-derived here:
//! there is exactly one implementation of the inferred-state table, and this
//! is a caller of it.
//!
//! # What this must never say
//!
//! Two truths are easy to blur and are kept apart deliberately.
//!
//! *Record is not Publish.* `docs/state-transition-and-dataflow-semantics.md`
//! §1 separates establishing an authoritative historical fact from applying
//! immutable state to an external mutable filesystem, and §16 makes each
//! Publish a separate effect observation with its own identity. So a Waking's
//! explanation describes what was preserved and recorded, never what was
//! published — whether or not the same values were later published is a
//! question about `PublishAttempt` records, which `why boundary` reads
//! separately.
//!
//! *Unknown is not failed.* A Waking with no `WakingResult` is potentially
//! executed. It is rendered as exactly that, with the effective
//! `ambiguous_retry` policy the Waking itself recorded, and never as a
//! failure, a timeout, or an attempt that did not run.

use crate::awaken_command::{
    GraphInstanceOutcomeReport, LeafOutcomeReport, consumer_branch_outcome,
};
use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::publish_transition::PublishTransition;
use giwri_domain::{ActivationId, ContentDigest, ContentRef, RecordId, RecordKind, WakingId};
use giwri_domain::{
    AuthorityContext, CanonicalJson, InvocationCause, ObservationTimestamp, clock_quality_keyword,
};
use giwri_domain::{assurance_keyword, principal_kind_keyword, selection_source_keyword};
use giwri_engine::{
    ActivationOrigin, ActivationRecord, ActivationResolutionFacts, BoundaryFailure, CaptureRecord,
    EdgeBindingDestination, EdgeBindingSourceReference, EdgeObligationOrigin, EdgeObligationRecord,
    EvaluatedRouteFact, ExecutionContinuationRecord, ExecutionFrontier, GraphInstanceRecord,
    GraphInstanceSource, InputConflictFact, InvocationValuesRecord, JoinDecisionRecord,
    LoopCarryStage, LoopCarryValueOrigin, LoopVisitRecord, ProjectAnchor, ProviderFacts,
    PublishAttempt, RealizationIdentity, RecordedSlot, ResolutionOutcome, ResolvedInput,
    ResolvedInputSet, ReuseDecision, RouteDecisionMatch, RouteDecisionRecord, RouteValueSelector,
    RuntimeResolution, RuntimeResolutionResult, StdioFragment, TerminalDisposition,
    TerminalOccurrenceCause, TerminalOccurrencePath, TerminalOccurrenceRecord, Waking,
    WakingResultEvidence, relation_keyword,
};
use giwri_engine::{AdmissionRecord, ExhaustionRecord, GroupResultRecord, MemberClaimRecord};
use giwri_history::{HistoryClosure, HistoryIdentity, RitualRevisionId};
use giwri_ritual::ProducerKind;
use giwri_store::{
    ContentStore, DurableRecordRegistry, LocalObjectStore, Promised, RecordRegistry,
    RegisteredRecord,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// One question about recorded execution history, narrowed away from the
/// static `why` questions the moment the argument parser has told them apart.
///
/// Separating them here is what keeps this module free of any arm for a
/// question it cannot answer: a static question names a Ritual document and
/// reads no record at all, so it never reaches this surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordedQuestion {
    /// What the recorded facts of one physical attempt say.
    Waking,
    /// Where the recorded facts leave one Activation.
    Activation,
    /// The deterministic witness of one Activation's input contradiction.
    InputConflict,
    /// What one engine-side boundary crossing did at the mutable filesystem.
    Boundary,
    /// What one Runtime-provider operation recorded.
    RuntimeResolution,
    /// The source, configuration, Capture, and Activations pinned by one run root.
    GraphInstance,
}

impl RecordedQuestion {
    /// Where a rejection of this question is located, in the same
    /// `why.<question>` style the static half already uses.
    #[must_use]
    pub const fn location(self) -> &'static str {
        match self {
            Self::Waking => "why.waking",
            Self::Activation => "why.activation",
            Self::InputConflict => "why.input-conflict",
            Self::Boundary => "why.boundary",
            Self::RuntimeResolution => "why.runtime-resolution",
            Self::GraphInstance => "why.graph-instance",
        }
    }
}

/// One immutable value as a recorded fact states it.
///
/// `content` keeps the canonical self-describing digest, per the recorded
/// decision that machine payloads stay canonical — as `capture --json`'s
/// tree field does. The bare content id is the human spelling, and it lives
/// in the rendered `statement` lines instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyValue {
    pub kind: String,
    pub content: String,
}

/// One input of a recorded resolved input set: which source class supplied it,
/// which recorded fact made it authoritative, and exactly what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyInput {
    pub source: String,
    pub provenance: String,
    pub slot: String,
    pub target: String,
    pub access: String,
    pub value: WhyValue,
    /// The recorded rendering of this input, as the record's own vocabulary
    /// states it.
    pub statement: String,
}

/// One scope of the effective envelope a Waking ran under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyScope {
    pub kind: String,
    pub path: String,
}

/// The effective execution envelope one Waking recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyEnvelope {
    pub scopes: Vec<WhyScope>,
    pub network: String,
    /// Every resource ceiling this Waking was authorized and enforced under.
    pub ceilings: WhyCeilings,
    pub ambiguous_retry: String,
    pub sandbox: String,
    /// What the payload's standard output was, as the payload could observe
    /// it: `captured` under a stated ceiling when a declared slot claimed it,
    /// `uncaptured` otherwise.
    pub stdout: WhyStreamEnvelope,
    /// The same for its standard error.
    pub stderr: WhyStreamEnvelope,
}

/// One stream's process-visible contract.
///
/// The mode and nothing else. The effective ceiling a claimed stream was
/// enforced under is one dimension of [`WhyCeilings`], stated once so the
/// explanation cannot disagree with itself. Which retention policy governed an
/// unclaimed stream is deliberately absent too: it is not something the payload
/// could observe, and it lives on the result beside the evidence it governs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyStreamEnvelope {
    pub mode: String,
}

/// The `EffectiveResourceCeilings` one Waking ran under, as history recorded
/// them.
///
/// Read from the Waking's own envelope and never re-derived: a historical
/// Waking must be explainable without consulting the current binary's default
/// constants (`docs/waking-resource-ceiling-semantics.md` §10). The two
/// engine-policy dimensions carry the status the backend established them
/// under, which on the explicitly unsandboxed path is `not_established`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyCeilings {
    pub wall_clock_ms: u64,
    /// The effective standard-output capture ceiling, present exactly when a
    /// declared slot claimed the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<u64>,
    /// The same for standard error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<u64>,
    pub core_file_bytes: u64,
    pub core_file_status: String,
    pub scratch_bytes: u64,
    pub scratch_entries: u64,
    pub scratch_status: String,
}

/// What became of one of a payload's own streams.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyStream {
    /// `semantic`, `diagnostic`, or `discard`.
    pub mode: String,
    /// Whether the reader saw the stream reach its own end.
    pub complete: bool,
    /// Whether more was written than is held.
    pub truncated: bool,
    /// How many bytes this record holds — zero whenever nothing was kept, even
    /// where the reader itself saw bytes.
    pub retained_bytes: u64,
    pub limit_bytes: u64,
    /// The capture itself for a semantic stream, and a fragment's retained
    /// beginning for a diagnostic one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// A fragment's retained end, present only when something was dropped
    /// between it and the head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<String>,
    /// What this stream means, in the engine's own words, so a reader is never
    /// left to infer an absence.
    pub statement: String,
}

/// What a Runtime provider could honestly say about which realization it
/// obtained. Absent identity text at `strength: "weak"` is not a missing
/// fact — it is the provider's own honest claim that nothing here compares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyRealizationIdentity {
    pub strength: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

fn identity_of(identity: &RealizationIdentity) -> WhyRealizationIdentity {
    WhyRealizationIdentity {
        strength: identity.strength().keyword().to_owned(),
        identity: match identity {
            RealizationIdentity::Strong(text) => Some(text.as_str().to_owned()),
            RealizationIdentity::Weak => None,
        },
    }
}

fn facts_map(facts: &ProviderFacts) -> BTreeMap<String, String> {
    facts
        .iter()
        .map(|(fact, value)| (fact.as_str().to_owned(), value.as_str().to_owned()))
        .collect()
}

/// The exact Runtime realization one Waking recorded as having actually used,
/// joined against the `RuntimeResolution`/`RuntimeResolutionResult` history —
/// never re-derived from the current Ritual document, which may since have
/// changed what a Runtime name means.
///
/// `status` is `"unknown"` only when the Waking names a result identity no
/// admitted record explains, which recorded history alone should never
/// produce for an authoritative Waking; it exists so this never panics on an
/// inconsistency it can instead report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// clone-accepted: the realization fields (realization_class, identity, platform, provenance, failure_code) are listed flat so this report's JSON keys are read off one struct; a #[serde(flatten)] realization struct shared with WhyRuntimeResolution would put five of its keys behind a second type with its own defaults, for a report whose whole point is to be read as one shape
pub struct WhyRuntime {
    pub runtime_resolution_result: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_authorized_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_clock_quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_clock_quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_definition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realization_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<WhyRealizationIdentity>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub platform: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provenance: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
}

/// One payload-secret requirement's recorded status, exactly as its
/// `WakingResult` states it — a name, a delivery class, a target, a source
/// class, and whether it resolved. Never a value: `docs/runtime-environment-
/// and-secret-semantics.md` §8.3 forbids retaining one, and this type has no
/// member that could carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhySecret {
    pub reference: String,
    pub delivery: String,
    pub target: String,
    pub source: String,
    pub resolved: bool,
    pub statement: String,
}

/// One declared slot as the recorded `WakingResult` states it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhySlot {
    pub slot: String,
    /// The value and kind observed, absent when the slot was not satisfied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<WhyValue>,
    /// The recorded failure keyword, absent when the slot was satisfied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsatisfied: Option<String>,
    /// This slot's recorded outcome as one line.
    pub statement: String,
}

/// What became of the private execution state after the attempt ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyCleanup {
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The engine's own account of what became of the private state.
    pub statement: String,
}

/// The recorded terminal facts of one attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyResult {
    pub record: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
    pub disposition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_code: Option<String>,
    /// Whether this is [`giwri_engine::AttemptOutcome::NeverLaunched`]: the
    /// Waking was authorized and its outcome is known, but no payload process
    /// was ever spawned. Derived from the registered detail code — `
    /// spawn_failed`/`secret_unresolved` are the only two a pre-launch
    /// failure can produce — never from a re-derived judgment.
    pub never_launched: bool,
    pub elapsed_ms: u64,
    pub candidates: Vec<WhySlot>,
    /// What became of the payload's standard output.
    pub stdout: WhyStream,
    /// What became of its standard error.
    pub stderr: WhyStream,
    pub cleanup: WhyCleanup,
    /// Every declared payload-secret requirement's recorded status, without
    /// values.
    pub secrets: Vec<WhySecret>,
}

/// The state of an attempt that never reported.
///
/// `statement` is the engine's own operator-facing account of the decision, so
/// this surface never paraphrases ambiguity into something more decisive than
/// what was recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAmbiguity {
    pub ambiguous_retry: String,
    pub replays: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor_ordinal: Option<u32>,
    pub statement: String,
    /// The diagnostic fragment this attempt's streams left behind, absent when
    /// none survived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fragment: Option<WhyFragment>,
    /// Why there is no fragment, present exactly when there is none. Said in
    /// words rather than left as an absence, because "nothing survived" and
    /// "nothing was ever captured" are different facts and a reader cannot tell
    /// them apart from a missing member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_fragment: Option<String>,
}

/// Whatever an ambiguous Waking's streams had said.
///
/// Diagnostic only. It does not establish that the command completed, populate
/// an output slot, prove or disprove an external effect, or alter the replay
/// decision above — a history with it and one without it authorize exactly the
/// same replay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyFragment {
    pub record: String,
    /// Advisory wall-clock observation; absent on legacy fragment records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
    pub stdout: WhyStream,
    pub stderr: WhyStream,
}

/// The answer to `why waking <waking-id>`.
///
/// Exactly one of `result` and `ambiguity` is present: an attempt has reported
/// or it has not, and there is no third recorded state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyWaking {
    pub waking: String,
    pub record: String,
    pub activation: String,
    pub summon: String,
    pub continuation: String,
    pub executor: String,
    /// Advisory wall-clock time at which this Waking authorized provider and
    /// payload work; it does not order this attempt against another executor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_clock_quality: Option<String>,
    /// Numeric uid the payload was authorized to run as.
    pub effective_uid: u32,
    /// Numeric gid the payload was authorized to run as.
    pub effective_gid: u32,
    pub attempt_ordinal: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_waking: Option<String>,
    pub resolved_input_set: String,
    /// Advisory chronology of this input set, absent on legacy records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_input_set_observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_input_set_clock_quality: Option<String>,
    /// The inputs that set states, absent when no admitted record names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<WhyInput>>,
    pub envelope: WhyEnvelope,
    /// The exact Runtime realization this attempt actually used.
    pub runtime: WhyRuntime,
    /// A weak-enforcement warning, present exactly when [`Self::envelope`]'s
    /// `sandbox` names a realization with no kernel-enforced isolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weak_warning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<WhyResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambiguity: Option<WhyAmbiguity>,
}

/// One recorded attempt at an Activation, in attempt-ordinal order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAttempt {
    pub ordinal: u32,
    pub waking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_clock_quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_clock_quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_waking: Option<String>,
    /// The disposition its `WakingResult` recorded, absent when it recorded
    /// none — which is potential execution, never failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposition: Option<String>,
}

/// How the Activation was settled, when its recorded facts settled it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyResolution {
    pub record: String,
    /// Whether `basis` names the attempt whose values these are
    /// (`"waking"`) or the prior resolution they were substituted from
    /// (`"substitution"`).
    ///
    /// Its own member rather than something a reader infers from the spelling
    /// of `basis`: a consumer routing on which kind of basis this is should
    /// read a field that says so, not parse an identity.
    pub basis_kind: String,
    pub basis: String,
    /// Advisory wall-clock observation; absent on legacy resolution records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
}

/// What exact-reuse planning decided for one Activation.
///
/// Present exactly when a decision was recorded, which is exactly when no
/// other record could state the answer. A Summon declaring `reuse = "never"`
/// has none: the resolved keyword says the decision was made by declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyReuse {
    pub record: String,
    /// `"hit"` or `"miss"`.
    pub outcome: String,
    /// The execution contract the decision was reached against, absent when
    /// the provider could not identify the userspace it realized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The prior resolution substituted, present exactly for a hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// How many distinct slot-value vectors the eligible sources held, present
    /// exactly for a hit. More than one is recorded evidence that the `exact`
    /// assertion was false; every one of those facts is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witnesses: Option<u32>,
    /// Which eligibility test refused, present exactly for a miss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The engine's own account of the decision.
    pub statement: String,
    /// Advisory wall-clock observation; absent on legacy decision records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
}

/// The answer to `why activation <activation-id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyActivation {
    pub activation: String,
    /// Advisory wall-clock observation; causal order remains explicit in the
    /// continuation and provenance relations below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
    /// Advisory wall-clock observation of the terminal disposition, when one
    /// is present in recorded history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_clock_quality: Option<String>,
    /// The frontier row's stable keyword, as [`FrontierState::keyword`]
    /// states it.
    pub state: String,
    /// The engine's own account of that row.
    pub statement: String,
    pub terminal: bool,
    pub authorizes_attempt: bool,
    pub attempts: Vec<WhyAttempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<WhyResolution>,
    /// What exact-reuse planning decided, absent when no decision was recorded
    /// — which is what a `reuse = "never"` Summon looks like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse: Option<WhyReuse>,
    /// The contradiction that terminalized it, present only for an
    /// `input_conflicted` Activation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<WhyConflictSummary>,
    /// The durable run and scheduler origin, when this Activation belongs to
    /// a provenance-bearing `GraphInstance`. Older histories omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<WhyActivationProvenance>,
}

/// The immutable run and scheduler origin recorded for one Activation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyActivationProvenance {
    pub graph_instance: String,
    pub continuation: String,
    pub summon: String,
    /// `entry` or `incoming_edges`.
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incoming_edges: Vec<WhyActivationEdge>,
    /// The exact admitted path identities that authorized this Activation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub obligations: Vec<WhyActivationObligation>,
    /// The AND-join decision that admitted this Activation, if it was joined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_decision: Option<String>,
    /// Bounded-cycle visit and carry lineage for a repeated Activation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_visit: Option<WhyLoopVisit>,
    /// Back-edge requests that were refused at this Activation's visit ceiling.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exhaustions: Vec<WhyRouteExhaustion>,
    /// A consumer-declared Activation's recorded admission: present exactly
    /// when `origin` is `admission`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission: Option<admission::WhyAdmission>,
}

/// One durable edge claim, with the route decision that admitted it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyActivationObligation {
    pub record: String,
    pub source: Option<String>,
    pub target: String,
    pub visit: Option<String>,
    pub cohort: Option<String>,
    pub bindings: Vec<WhyObligationBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_decision: Option<WhyRouteDecision>,
}

/// One exact source-to-destination binding fixed by an edge obligation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyObligationBinding {
    pub destination: String,
    pub source: String,
}

/// The immutable scheduler decision behind an admitted route edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyRouteDecision {
    pub record: String,
    pub route_site: String,
    pub terminal_fate: String,
    pub matching: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposition: Option<String>,
    pub matched_rules: Vec<serde_json::Value>,
    pub evaluated_facts: Vec<WhyEvaluatedRouteFact>,
    pub requested_targets: Vec<String>,
    pub admitted_targets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waking_result: Option<String>,
}

/// A typed selector consulted by one `RouteDecision`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyEvaluatedRouteFact {
    pub kind: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
}

/// The cycle visit that scoped a repeated Activation, including carry origins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyLoopVisit {
    pub record: String,
    pub scope_continuation: String,
    pub cycle_entry: String,
    pub ordinal: u32,
    pub budget: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_visit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_edge_decision: Option<String>,
    pub carries: Vec<WhyLoopCarry>,
}

/// A durable back-edge request that could not be admitted under its visit cap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyRouteExhaustion {
    pub terminal_occurrence: String,
    pub route_decision: String,
    pub route_site: String,
    pub requested_target: String,
    pub cycle_entry: String,
    pub visit: u32,
    pub max_visits: u32,
}

/// One immutable carry value and the first/next fact that supplied it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyLoopCarry {
    pub name: String,
    pub value: String,
    pub stage: String,
    pub origin: WhyLoopCarryOrigin,
}

/// The closed source family behind a carried value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WhyLoopCarryOrigin {
    ProjectCapture {
        graph_instance: String,
        capture: String,
    },
    InvocationArgument {
        invocation_values: String,
        argument: String,
    },
    ActivationResolution {
        resolution: String,
        slot: String,
        visit: String,
    },
}

/// One declared predecessor in the scheduler's recorded AND-join.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyActivationEdge {
    pub producer: String,
    pub producer_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_activation: Option<String>,
    pub activated: bool,
}

/// One exact source or effective-configuration value pinned by a run root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyPinnedContent {
    pub identity: String,
    /// Exact decoded UTF-8 content, not re-read or reconstructed from a file.
    pub content: String,
}

/// The source locator and the independent relation to the admission Capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceSource {
    /// `project_relative` or `external_local_path`.
    pub kind: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matches_loaded_text: Option<bool>,
}

/// The answer to `why graph-instance <graph-instance-id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstance {
    pub graph_instance: String,
    pub continuation: String,
    pub started_at_utc_ms: i64,
    pub clock_quality: String,
    pub executor_profile: String,
    pub giwri_version: String,
    pub project: String,
    pub admission_capture: String,
    pub admission_tree: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission_capture_observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission_capture_clock_quality: Option<String>,
    pub definition_text: WhyPinnedContent,
    /// Absent exactly for a consumer-declared (0.6) instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_ritual: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_fault_overlay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_run_metadata: Option<String>,
    /// Absent exactly for a consumer-declared (0.6) instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elaborated_graph: Option<String>,
    pub effective_configuration: WhyPinnedContent,
    /// Canonical JSON values frozen by the root `InvocationValues` fact.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invocation_arguments: Vec<WhyInvocationArgument>,
    pub source: WhyGraphInstanceSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ritual_revision: Option<String>,
    /// The complete verified continuation tree for this `GraphInstance`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub continuations: Vec<WhyGraphInstanceContinuation>,
    /// One independently projected result for each selected leaf. Sibling
    /// Activations are never combined into one synthetic branch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<WhyGraphInstanceBranch>,
    /// Compatibility projection for root-only histories. When the run has
    /// descendants, use `branches` because the Activation state is branch-local.
    pub activations: Vec<WhyGraphInstanceActivation>,
}

/// One effective named value pinned by a root invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyInvocationArgument {
    pub name: String,
    /// Canonical JSON source text for the immutable `JsonValue` object.
    pub json: String,
    pub origin: String,
}

/// One node in a `GraphInstance`'s recorded continuation tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceContinuation {
    pub continuation: String,
    /// Local Awakening concurrency cap governing this continuation, absent
    /// only for histories recorded before execution-policy persistence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_in_flight: Option<u8>,
    /// Advisory wall-clock observation; causal order is expressed by `parent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The exact direct-segment cut this continuation froze from its parent.
    /// The root has no cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontier: Option<Vec<String>>,
}

/// The composed state of one explicitly selected leaf continuation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceBranch {
    pub leaf: String,
    pub lineage: Vec<String>,
    pub segments: Vec<WhyContinuationSegment>,
    pub activations: Vec<WhyGraphInstanceActivation>,
}

/// The direct execution facts attributed to one continuation in a branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyContinuationSegment {
    pub continuation: String,
    pub records: Vec<String>,
    pub activations: Vec<String>,
    pub wakings: Vec<String>,
}

/// One recorded visit in a branch-specific `GraphInstance` projection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceActivation {
    pub continuation: String,
    pub activation: String,
    pub summon: String,
    pub state: String,
    /// Advisory wall-clock observation, independent of branch/causal order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
    pub provenance: WhyActivationProvenance,
}

/// The provenance envelope one boundary crossing recorded, as this surface
/// states it: whose authority was exercised, what caused the operation, and
/// which execution environment physically performed it. The three stay
/// separate here exactly as they do in the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAuthority {
    /// The run the boundary Activation belonged to.
    pub continuation: String,
    /// The kind of actor whose authority was exercised.
    pub principal: String,
    /// How the recorded principal was established.
    pub selection_source: String,
    /// The strength of the evidence behind it.
    pub assurance: String,
    /// Advisory timestamp of this independently created boundary fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
    /// The execution environment that performed the crossing, absent for an
    /// operation no engine executed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor: Option<String>,
}

/// The answer to `why boundary <activation-id>`: what one engine-side
/// filesystem crossing did, and what it left behind.
///
/// No Waking appears anywhere in it, because none exists: a boundary
/// Activation is executed by the engine itself. What takes a Waking's place is
/// the recorded crossing — a `CaptureRecord` for an observation, a
/// `PublishAttempt` for an application — and its own cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyBoundary {
    pub activation: String,
    /// Which direction the boundary was crossed in: `capture` or `publish`.
    pub kind: String,
    /// The record that says so.
    pub record: String,
    /// The frontier row's stable keyword.
    pub state: String,
    /// The recorded outcome's own keyword, as the crossing's family spells it.
    pub outcome: String,
    /// Advisory wall-clock observation of the Activation's terminal
    /// disposition, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_clock_quality: Option<String>,
    /// Where the crossing touched the mutable filesystem.
    pub location: String,
    /// The immutable value the crossing produced or applied.
    pub value: String,
    /// What the crossing did to the destination: what it created, replaced,
    /// removed, could not settle, left standing under a staging name, and what
    /// it preserved or merged on the way.
    ///
    /// The same conversion `giwri publish` reports its own outcome through, so
    /// the explanation an operator reaches for long afterwards says exactly
    /// what the publication said at the time. Omitted when the crossing states
    /// none of it — an observation, or a failure that touched nothing.
    #[serde(default, skip_serializing_if = "PublishTransition::is_silent")]
    pub transition: PublishTransition,
    /// Whether the destination may now differ from both its prior state and
    /// the complete intended state.
    pub ambiguous: bool,
    /// What an operator may do about an ambiguous destination. Present only
    /// when the crossing was ambiguous, because there is nothing to guide
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<String>,
    pub authority: WhyAuthority,
    /// The engine's own account of the crossing.
    pub statement: String,
}

/// What an operator may do about a destination GIWRI could not establish.
///
/// `docs/boundary-summon-semantics.md` §6: there is no automatic replay and no
/// automatic cleanup, and a second Publish must never be triggered from
/// `publish_ambiguous` as a retry shortcut. Control policy may route
/// diagnosis, Capture, notification, or human review — and the graph layer
/// refuses to author a Publish successor at all.
const AMBIGUITY_GUIDANCE: &str = "the destination may differ from both its prior state and the \
                                  complete intended state; there is no automatic replay and no \
                                  automatic cleanup — route diagnosis, a Capture of the \
                                  destination, notification, or human review, never a second \
                                  Publish";

/// The short form of a contradiction: which record witnesses it, and which
/// nodes disagree. The whole witness is `why input-conflict`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyConflictSummary {
    pub record: String,
    pub nodes: Vec<String>,
    /// Advisory wall-clock observation; absent on legacy conflict records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
}

/// One contradicting pair of the deterministic overlap witness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyOverlap {
    pub first: WhyInput,
    pub second: WhyInput,
    pub relation: String,
    pub node: String,
    pub disagreement: String,
    /// What the containing projection holds at the node, absent when it holds
    /// nothing there at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<WhyValue>,
    pub asserted: WhyValue,
    /// The engine's own account of the disagreement.
    pub statement: String,
}

/// The answer to `why input-conflict <activation-id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyInputConflict {
    pub activation: String,
    pub record: String,
    /// Advisory wall-clock observation; absent on legacy conflict records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_quality: Option<String>,
    pub overlaps: Vec<WhyOverlap>,
}

/// The answer to `why runtime-resolution <record-id>`: what one authoritative
/// Runtime-provider operation recorded, distinct from either Waking class —
/// a `RuntimeResolution` failure means provider setup produced no Waking at
/// all, and an `ambiguous` status means the operation was authorized and
/// never reported, which proves no workflow payload may have run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// clone-accepted: same realization fields as WhyRuntime, listed flat for the same reason; the two reports differ in what is optional (provider, status) and a shared flattened struct would have to pick one
pub struct WhyRuntimeResolution {
    pub resolution: String,
    pub runtime: String,
    pub runtime_definition: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_clock_quality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_observed_at_utc_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_clock_quality: Option<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realization_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<WhyRealizationIdentity>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub platform: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub provenance: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    pub statement: String,
}

/// Every recorded family this surface reads, decoded once, plus the frontier
/// those same facts place each Activation on.
///
/// Read once per invocation and then only asked questions: nothing here
/// consults the store again while an answer is being composed, so one answer
/// describes one durable state rather than several.
#[derive(Debug)]
pub struct Recorded {
    content: Arc<ContentStore<LocalObjectStore>>,
    wakings: Vec<Waking>,
    evidence: Vec<WakingResultEvidence>,
    resolutions: Vec<ActivationResolutionFacts>,
    conflicts: Vec<InputConflictFact>,
    input_sets: Vec<ResolvedInputSet>,
    runtime_resolutions: Vec<RuntimeResolution>,
    runtime_resolution_results: Vec<RuntimeResolutionResult>,
    /// Every recorded Capture observation. Only the boundary-caused ones name
    /// an Activation, and the cause is where that association lives.
    captures: Vec<CaptureRecord>,
    /// Every recorded Publish attempt, likewise.
    attempts: Vec<PublishAttempt>,
    /// Terminal dispositions are deliberately minimal, but a failed boundary
    /// crossing has no `CaptureRecord` or `PublishAttempt` to carry its identity.
    terminals: Vec<TerminalDisposition>,
    /// The durable detail of every boundary crossing that did not resolve.
    /// Annotation beside those terminals, and absent from a history recorded
    /// before the family existed — which is why the answer below still has a
    /// truthful minimal form.
    boundary_failures: Vec<BoundaryFailure>,
    /// Whatever an ambiguous Waking's own streams had said. Annotation beside
    /// a terminal fact that is *absent*, and absent itself for the ordinary
    /// case — a Waking lost to the engine's own death leaves no reader behind
    /// to write one.
    fragments: Vec<StdioFragment>,
    /// What exact-reuse planning decided, for every Activation whose decision
    /// no other family could state: every substitution, and every `exact`
    /// miss. A Summon declaring `never` has none, and its absence beside the
    /// resolved keyword is the explanation rather than a gap.
    reuse_decisions: Vec<ReuseDecision>,
    graph_instances: Vec<GraphInstanceRecord>,
    invocation_values: Vec<InvocationValuesRecord>,
    continuations: Vec<ExecutionContinuationRecord>,
    activations: Vec<ActivationRecord>,
    loop_visits: Vec<LoopVisitRecord>,
    edge_obligations: Vec<EdgeObligationRecord>,
    route_decisions: Vec<RouteDecisionRecord>,
    join_decisions: Vec<JoinDecisionRecord>,
    terminal_occurrences: Vec<TerminalOccurrenceRecord>,
    /// The consumer-declared (0.6) families `why activation` renders.
    admission_decisions: Vec<AdmissionRecord>,
    exhaustions: Vec<ExhaustionRecord>,
    group_results: Vec<GroupResultRecord>,
    member_claims: Vec<MemberClaimRecord>,
    snapshot: Vec<RegisteredRecord>,
    frontier: ExecutionFrontier,
    definition_history: HistoryClosure,
}

/// One project's opened substrate, and the question located against it.
///
/// It exists so each family below is one short, ordinary read rather than a
/// five-argument call: the store, the registry, and where a rejection is
/// located are the same three things for every one of them.
struct Reads<'engine> {
    content: &'engine ContentStore<LocalObjectStore>,
    snapshot: &'engine [RegisteredRecord],
    location: &'engine str,
}

impl Reads<'_> {
    /// One recorded family, through the ordinary trusted read of the one
    /// snapshot this explanation is using.
    ///
    /// The rejection is mapped in a `match` rather than through a closure
    /// because this is generic: one closure per instantiated family would be
    /// several distinct functions where only the first read a broken store
    /// ever reaches, and one shared rule stated once is what is wanted here
    /// either way.
    fn family<T>(
        &self,
        kind: RecordKind,
        decode: fn(&[u8]) -> Result<T, giwri_engine::RecordDecodeError>,
    ) -> Result<Vec<T>, GiwriError> {
        let mut records = Vec::new();
        for admission in self
            .snapshot
            .iter()
            .copied()
            .filter(|admission| admission.kind() == kind)
        {
            let bytes = match self.content.load(&admission.digest()) {
                Ok(bytes) => bytes,
                Err(error) => {
                    return Err(unreadable(
                        self.location,
                        &giwri_engine::RecoveryFailure::Storage(error),
                    ));
                }
            };
            let record = match decode(&bytes) {
                Ok(record) => record,
                Err(cause) => {
                    return Err(unreadable(
                        self.location,
                        &giwri_engine::RecoveryFailure::Undecodable {
                            record: admission.id(),
                            cause,
                        },
                    ));
                }
            };
            records.push(record);
        }
        Ok(records)
    }
}

/// One recorded `WakingResult` body, validated whole before any projection of
/// it is believed.
///
/// [`WakingResultEvidence`] is a projection: it reads the members this surface
/// renders and, by construction, does not close the body. That is correct for a
/// reader routing on three fields, and wrong for the moment history is first
/// trusted — a projection asked to be the only check accepts a body carrying
/// arbitrary extra top-level members, and accepts a `disposition_detail` whose
/// `terminal_evidence` is anything at all, because it claims that member only so
/// the nested object reads completely.
///
/// So the full pass runs first and the projection runs on a body that has
/// already been held to every member the family writes. What an operator is
/// shown is then a rendering of history that decoded whole, rather than of the
/// parts of it this command happened to look at.
fn validated_waking_result(
    bytes: &[u8],
) -> Result<WakingResultEvidence, giwri_engine::RecordDecodeError> {
    giwri_engine::WakingResult::validate_body(bytes)?;
    WakingResultEvidence::decode(bytes)
}

fn unreadable(location: &str, error: &giwri_engine::RecoveryFailure) -> GiwriError {
    GiwriError::from(ExecError::new(
        location.to_owned(),
        ExecErrorKind::UnreadableRecordedHistory(error.to_string()),
    ))
}

fn map_record_storage<T>(
    result: giwri_store::StoreResult<T>,
    location: &str,
) -> Result<T, GiwriError> {
    result.map_err(|error| {
        GiwriError::from(ExecError::new(
            location.to_owned(),
            ExecErrorKind::Storage(error.to_string()),
        ))
    })
}

impl Recorded {
    /// Reads every family this surface can answer from, through the ordinary
    /// trusted reads, and classifies the frontier through the one
    /// implementation of the inferred-state table.
    fn read(location: &str, anchored: &ProjectAnchor) -> Result<Self, GiwriError> {
        // Opened through the anchor's descriptor pathname, so both handles are
        // the same project's — and located by the name the operator spelled,
        // because a refusal naming a file descriptor explains nothing.
        let located = anchored.path().display().to_string();
        let held = anchored.descriptor_path();
        let objects = map_record_storage(LocalObjectStore::create(&held), &located)?;
        let content = Arc::new(ContentStore::new(objects));
        let registry = map_record_storage(
            DurableRecordRegistry::create(&held, content.clone()),
            &located,
        )?;
        let snapshot = map_record_storage(registry.enumerate(None), &located)?;

        let reads = Reads {
            content: content.as_ref(),
            snapshot: &snapshot,
            location,
        };
        let wakings = reads.family(RecordKind::Waking, Waking::decode)?;
        let evidence = reads.family(RecordKind::WakingResult, validated_waking_result)?;
        let facts = ActivationResolutionFacts::decode;
        let resolutions = reads.family(RecordKind::ActivationResolution, facts)?;
        let conflicts = reads.family(RecordKind::InputConflict, InputConflictFact::decode)?;
        let input_sets = reads.family(RecordKind::ResolvedInputSet, ResolvedInputSet::decode)?;
        let runtime_resolutions =
            reads.family(RecordKind::RuntimeResolution, RuntimeResolution::decode)?;
        let runtime_resolution_results = reads.family(
            RecordKind::RuntimeResolutionResult,
            RuntimeResolutionResult::decode,
        )?;
        let frontier = match giwri_engine::reconstruct_from_snapshot(
            reads.content,
            reads.snapshot,
            &Promised::nothing(),
        ) {
            Ok(frontier) => frontier,
            Err(error) => return Err(unreadable(location, &error)),
        };
        // Read after the frontier, not before: reconstruction is the read that
        // must fail first for a history that does not verify, because its
        // refusal is the one that speaks for the whole of it rather than for
        // one family this surface happens to ask about.
        let captures = reads.family(RecordKind::Capture, CaptureRecord::decode)?;
        let attempts = reads.family(RecordKind::PublishAttempt, PublishAttempt::decode)?;
        let terminals =
            reads.family(RecordKind::TerminalDisposition, TerminalDisposition::decode)?;
        let boundary_failures =
            reads.family(RecordKind::BoundaryFailure, BoundaryFailure::decode)?;
        let fragments = reads.family(RecordKind::StdioFragment, StdioFragment::decode)?;
        let reuse_decisions = reads.family(RecordKind::ReuseDecision, ReuseDecision::decode)?;
        let graph_instances =
            reads.family(RecordKind::GraphInstance, GraphInstanceRecord::decode)?;
        let invocation_values =
            reads.family(RecordKind::InvocationValues, InvocationValuesRecord::decode)?;
        let continuations = reads.family(
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )?;
        let activations = reads.family(RecordKind::Activation, ActivationRecord::decode)?;
        let loop_visits = reads.family(RecordKind::LoopVisit, LoopVisitRecord::decode)?;
        let edge_obligations =
            reads.family(RecordKind::EdgeObligation, EdgeObligationRecord::decode)?;
        let route_decisions =
            reads.family(RecordKind::RouteDecision, RouteDecisionRecord::decode)?;
        let join_decisions = reads.family(RecordKind::JoinDecision, JoinDecisionRecord::decode)?;
        let terminal_occurrences = reads.family(
            RecordKind::TerminalOccurrence,
            TerminalOccurrenceRecord::decode,
        )?;
        let admission_decisions =
            reads.family(RecordKind::AdmissionDecision, AdmissionRecord::decode)?;
        let exhaustions = reads.family(RecordKind::Exhaustion, ExhaustionRecord::decode)?;
        let group_results = reads.family(RecordKind::GroupResult, GroupResultRecord::decode)?;
        let member_claims = reads.family(RecordKind::MemberClaim, MemberClaimRecord::decode)?;
        let definition_history = giwri_history::load_history(reads.content, &registry)
            .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
        Ok(Self {
            content,
            wakings,
            evidence,
            resolutions,
            conflicts,
            input_sets,
            runtime_resolutions,
            runtime_resolution_results,
            captures,
            attempts,
            terminals,
            boundary_failures,
            fragments,
            reuse_decisions,
            graph_instances,
            invocation_values,
            continuations,
            activations,
            loop_visits,
            edge_obligations,
            route_decisions,
            join_decisions,
            terminal_occurrences,
            admission_decisions,
            exhaustions,
            group_results,
            member_claims,
            snapshot,
            frontier,
            definition_history,
        })
    }

    /// Whether any recorded fact names this attempt.
    fn names_waking(&self, waking: WakingId) -> bool {
        self.wakings.iter().any(|record| record.waking() == waking)
    }

    /// Whether any recorded fact mentions this Activation.
    fn names_activation(&self, activation: ActivationId) -> bool {
        self.frontier
            .activations()
            .iter()
            .any(|frontier| frontier.activation() == activation)
            || self
                .activations
                .iter()
                .any(|record| record.activation_id() == activation)
    }

    /// Every attempt at one Activation, in recorded attempt-ordinal order.
    fn attempts_at(&self, activation: ActivationId) -> Vec<&Waking> {
        let mut attempts: Vec<&Waking> = self
            .wakings
            .iter()
            .filter(|waking| waking.activation() == activation)
            .collect();
        attempts.sort_by_key(|waking| waking.coordinates().ordinal());
        attempts
    }

    /// The terminal evidence of one attempt, when it reported.
    fn evidence_of(&self, waking: WakingId) -> Option<&WakingResultEvidence> {
        self.evidence
            .iter()
            .find(|evidence| evidence.waking() == waking)
    }

    /// The `RuntimeResolutionResult` this identity names.
    fn runtime_resolution_result(&self, id: RecordId) -> Option<&RuntimeResolutionResult> {
        self.runtime_resolution_results
            .iter()
            .find(|result| result.id() == id)
    }

    /// The `RuntimeResolution` this identity names.
    fn runtime_resolution(&self, id: RecordId) -> Option<&RuntimeResolution> {
        self.runtime_resolutions
            .iter()
            .find(|resolution| resolution.id() == id)
    }

    /// The successful result recorded for `resolution`, when provider
    /// activity ever produced one.
    fn result_of_resolution(&self, resolution: RecordId) -> Option<&RuntimeResolutionResult> {
        self.runtime_resolution_results
            .iter()
            .find(|result| result.resolution() == resolution)
    }
}

/// One durable observation identity, read as both of the families a `why`
/// question can be asked about.
///
/// A durable observation is a `UUIDv7` and nothing else — the identity does
/// not say which family admitted it — so text naming one names a candidate of
/// every family, and only the recorded facts can say which family it actually
/// belongs to. That is what makes a family mismatch answerable at all rather
/// than indistinguishable from an unrecorded identity.
fn observation(value: &str) -> Option<(WakingId, ActivationId)> {
    let waking: WakingId = value.parse().ok()?;
    let activation = ActivationId::from_uuid(waking.as_uuid()).ok()?;
    Some((waking, activation))
}

/// The attempt `value` names, or a located rejection saying whether it is
/// unreadable, unrecorded, or a fact of the family the question is not about.
fn resolve_waking(recorded: &Recorded, value: &str) -> Result<WakingId, GiwriError> {
    let location = RecordedQuestion::Waking.location();
    let Some((waking, activation)) = observation(value) else {
        return Err(malformed(location, "Waking", value));
    };
    if recorded.names_waking(waking) {
        return Ok(waking);
    }
    if recorded.names_activation(activation) {
        return Err(mismatched(location, value, "Waking", "Activation"));
    }
    Err(GiwriError::from(ExecError::new(
        location,
        ExecErrorKind::UnknownWaking(value.to_owned()),
    )))
}

/// As [`resolve_waking`], for the two questions asked about an Activation.
fn resolve_activation(
    recorded: &Recorded,
    location: &'static str,
    value: &str,
) -> Result<ActivationId, GiwriError> {
    let Some((waking, activation)) = observation(value) else {
        return Err(malformed(location, "Activation", value));
    };
    if recorded.names_activation(activation) {
        return Ok(activation);
    }
    if recorded.names_waking(waking) {
        return Err(mismatched(location, value, "Activation", "Waking"));
    }
    Err(GiwriError::from(ExecError::new(
        location,
        ExecErrorKind::UnknownActivation(value.to_owned()),
    )))
}

fn malformed(location: &str, expected: &'static str, value: &str) -> GiwriError {
    GiwriError::from(ExecError::new(
        location.to_owned(),
        ExecErrorKind::MalformedObservationId {
            expected,
            value: value.to_owned(),
        },
    ))
}

fn mismatched(location: &str, value: &str, asked: &'static str, found: &'static str) -> GiwriError {
    GiwriError::from(ExecError::new(
        location.to_owned(),
        ExecErrorKind::RecordKindMismatch {
            value: value.to_owned(),
            asked,
            found,
        },
    ))
}

/// The Runtime-provider operation `value` names — a `RuntimeResolution` or a
/// `RuntimeResolutionResult` identity. Unlike Waking/Activation, both are
/// ordinary [`RecordId`]s that already state their own family (`kind:uuid`),
/// so no observation-trick matching is needed: the identity is self-locating.
fn resolve_runtime_resolution<'a>(
    recorded: &'a Recorded,
    value: &str,
) -> Result<(&'a RuntimeResolution, Option<&'a RuntimeResolutionResult>), GiwriError> {
    let location = RecordedQuestion::RuntimeResolution.location();
    let id: RecordId = value
        .parse()
        .map_err(|error: giwri_domain::RecordIdError| {
            GiwriError::from(ExecError::new(
                location,
                ExecErrorKind::MalformedRuntimeResolutionId {
                    value: value.to_owned(),
                    detail: error.to_string(),
                },
            ))
        })?;
    let unknown = || {
        GiwriError::from(ExecError::new(
            location,
            ExecErrorKind::UnknownRuntimeResolution(value.to_owned()),
        ))
    };
    match id.kind() {
        RecordKind::RuntimeResolution => {
            let resolution = recorded.runtime_resolution(id).ok_or_else(unknown)?;
            Ok((resolution, recorded.result_of_resolution(id)))
        }
        RecordKind::RuntimeResolutionResult => {
            let result = recorded.runtime_resolution_result(id).ok_or_else(unknown)?;
            let resolution = recorded
                .runtime_resolution(result.resolution())
                .ok_or_else(unknown)?;
            Ok((resolution, Some(result)))
        }
        other => Err(mismatched(
            location,
            value,
            "RuntimeResolution",
            other.keyword(),
        )),
    }
}

/// Answers `why runtime-resolution <record-id>`: what one authoritative
/// Runtime-provider operation recorded, distinct from either Waking class the
/// R7 plan names.
///
/// # Errors
///
/// Returns [`GiwriError`] when the identity is unreadable, names no recorded
/// `RuntimeResolution`/`RuntimeResolutionResult`, or names a recorded fact of
/// another family.
pub fn explain_runtime_resolution(
    recorded: &Recorded,
    value: &str,
) -> Result<WhyRuntimeResolution, GiwriError> {
    let (resolution, result) = resolve_runtime_resolution(recorded, value)?;
    let authorized_at = resolution.authorized_at();
    let (result_observed_at_utc_ms, result_clock_quality) =
        observation_timestamp_parts(result.map(giwri_engine::RuntimeResolutionResult::observed_at));
    let mut answer = WhyRuntimeResolution {
        resolution: resolution.id().to_string(),
        runtime: resolution.runtime().as_str().to_owned(),
        runtime_definition: resolution.runtime_definition().to_string(),
        provider: resolution.provider().as_str().to_owned(),
        authorized_at_utc_ms: Some(authorized_at.utc_ms()),
        authorization_clock_quality: Some(clock_quality_keyword(authorized_at.clock()).to_owned()),
        result: result.map(|result| result.id().to_string()),
        result_observed_at_utc_ms,
        result_clock_quality,
        status: "ambiguous".to_owned(),
        realization_class: None,
        identity: None,
        platform: BTreeMap::new(),
        provenance: BTreeMap::new(),
        failure_code: None,
        statement: String::new(),
    };
    answer.statement = match result {
        None => format!(
            "RuntimeResolution {} authorized '{}' to realize Runtime '{}', and recorded no \
             result: provider setup produced no Waking -- an ambiguous provider operation that \
             proves no workflow payload may have run",
            answer.resolution, answer.provider, answer.runtime
        ),
        Some(result) => match result.outcome() {
            ResolutionOutcome::Resolved(facts) => {
                "resolved".clone_into(&mut answer.status);
                answer.realization_class = Some(facts.class().as_str().to_owned());
                answer.identity = Some(identity_of(facts.identity()));
                answer.platform = facts_map(facts.platform());
                answer.provenance = facts_map(facts.provenance());
                format!(
                    "RuntimeResolution {} resolved: '{}' realized Runtime '{}' as a '{}' \
                     realization",
                    answer.resolution,
                    answer.provider,
                    answer.runtime,
                    facts.class()
                )
            }
            ResolutionOutcome::Failed(refusal) => {
                "failed".clone_into(&mut answer.status);
                answer.failure_code = Some(refusal.code().as_str().to_owned());
                answer.provenance = facts_map(refusal.provenance());
                format!(
                    "RuntimeResolution {} failed ({}): provider setup produced no Waking -- no \
                     workflow payload may have run under this operation",
                    answer.resolution,
                    refusal.code()
                )
            }
        },
    };
    Ok(answer)
}

/// Renders every stated fact under `heading`, one indented line each, in the
/// stable name order [`ProviderFacts`] already iterates in.
///
/// Shared between `why waking` and `why runtime-resolution` so a provider's
/// platform requirements and provenance render identically for either
/// question, from the one [`facts_map`] decode this module already performs.
///
/// It knows no provider vocabulary at all, which is what lets one renderer
/// state every provider's own stable field names: the OCI ones
/// `crate::hermetic_provider`/`crate::hermetic_resolution` state (`source`,
/// `config-digest`, `layer-count`, `distribution-tool`, `application-tool`,
/// `image-env-count`, `resolved-index-digest`, `image-env-malformed-count`),
/// the Nix ones `crate::hermetic_provider`/`crate::hermetic_store_resolution`
/// state (`source`, `closure-count`, `realization-tool-version`,
/// `realization-tool-origin`), and the `provider`/`detail` a refusal of
/// either states. No second decode path is invented here: this only formats
/// what `facts_map` already produced.
fn render_facts(indent: &str, heading: &str, facts: &BTreeMap<String, String>) -> Vec<String> {
    if facts.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![format!("{indent}{heading}:")];
    for (fact, value) in facts {
        lines.push(format!("{indent}  {fact}: {value}"));
    }
    lines
}

/// Renders the human-readable answer to `why runtime-resolution`.
#[must_use]
pub fn render_runtime_resolution(answer: &WhyRuntimeResolution) -> String {
    let mut lines = vec![answer.statement.clone()];
    append_observation_time(
        &mut lines,
        "  ",
        "RuntimeResolution authorization",
        answer.authorized_at_utc_ms,
        answer.authorization_clock_quality.as_deref(),
    );
    if let Some(result) = &answer.result {
        lines.push(format!("  result {result}"));
        append_observation_time(
            &mut lines,
            "  ",
            "RuntimeResolutionResult",
            answer.result_observed_at_utc_ms,
            answer.result_clock_quality.as_deref(),
        );
    }
    lines.push(format!("  provider: {}", answer.provider));
    if let Some(identity) = &answer.identity {
        lines.push(match &identity.identity {
            Some(text) => format!("  identity: {} {text}", identity.strength),
            None => format!("  identity: {} (no comparable identity)", identity.strength),
        });
    }
    lines.extend(render_facts("  ", "platform", &answer.platform));
    lines.extend(render_facts("  ", "provenance", &answer.provenance));
    lines.join("\n")
}

fn value_of(value: giwri_engine::ImmutableValue) -> WhyValue {
    WhyValue {
        kind: value.kind().as_str().to_owned(),
        content: value.content().to_string(),
    }
}

fn input_of(input: &ResolvedInput) -> WhyInput {
    WhyInput {
        source: input.source().keyword().to_owned(),
        provenance: input.provenance().to_string(),
        slot: input.slot().as_str().to_owned(),
        target: input.target().as_node().to_owned(),
        access: input.access().keyword().to_owned(),
        value: value_of(input.value()),
        statement: input.to_string(),
    }
}

fn slot_of(slot: &RecordedSlot) -> WhySlot {
    match slot {
        RecordedSlot::Satisfied { slot, kind, value } => WhySlot {
            slot: slot.as_str().to_owned(),
            value: Some(WhyValue {
                kind: kind.keyword().to_owned(),
                content: value.to_string(),
            }),
            unsatisfied: None,
            statement: format!(
                "slot '{slot}' = {} {}",
                kind.keyword(),
                ContentRef::from(*value)
            ),
        },
        RecordedSlot::Unsatisfied { slot, failure } => WhySlot {
            slot: slot.as_str().to_owned(),
            value: None,
            unsatisfied: Some((*failure).to_owned()),
            statement: format!("slot '{slot}' was not satisfied: {failure}"),
        },
    }
}

/// Whether `detail` is one of the two registered codes a pre-launch failure
/// can produce (`spawn_failed`/`secret_unresolved`), which are the only two
/// [`giwri_engine::PreLaunchFailure::detail`] ever returns. Every other
/// registered code classifies an attempt whose payload did launch.
fn never_launched(detail: Option<giwri_engine::DetailCode>) -> bool {
    matches!(
        detail,
        Some(giwri_engine::DetailCode::SpawnFailed | giwri_engine::DetailCode::SecretUnresolved)
    )
}

fn secret_of(secret: &giwri_engine::RecordedSecretProvenance) -> WhySecret {
    let status = if secret.resolved() {
        "resolved"
    } else {
        "unresolved"
    };
    WhySecret {
        reference: secret.reference().as_str().to_owned(),
        delivery: secret.delivery().to_owned(),
        target: secret.target().to_owned(),
        source: secret.source().to_owned(),
        resolved: secret.resolved(),
        statement: format!(
            "secret '{}' delivered by {}={} from '{}': {status}",
            secret.reference(),
            secret.delivery(),
            secret.target(),
            secret.source()
        ),
    }
}

fn result_of(evidence: &WakingResultEvidence) -> WhyResult {
    WhyResult {
        record: evidence.id().to_string(),
        observed_at_utc_ms: Some(evidence.observed_at().utc_ms()),
        clock_quality: Some(clock_quality_keyword(evidence.observed_at().clock()).to_owned()),
        disposition: evidence.disposition().key().to_owned(),
        detail_code: evidence.detail().map(|code| code.keyword().to_owned()),
        never_launched: never_launched(evidence.detail()),
        elapsed_ms: evidence.elapsed_ms(),
        candidates: evidence.candidates().iter().map(slot_of).collect(),
        stdout: stream_of(evidence.stdio().stdout()),
        stderr: stream_of(evidence.stdio().stderr()),
        cleanup: WhyCleanup {
            outcome: evidence.cleanup().keyword().to_owned(),
            detail: evidence.cleanup().failure().map(str::to_owned),
            statement: evidence.cleanup().to_string(),
        },
        secrets: evidence.secrets().secrets().iter().map(secret_of).collect(),
    }
}

fn observation_timestamp_parts(
    observed_at: Option<ObservationTimestamp>,
) -> (Option<i64>, Option<String>) {
    (
        observed_at.map(ObservationTimestamp::utc_ms),
        observed_at.map(|time| clock_quality_keyword(time.clock()).to_owned()),
    )
}

/// The ambiguity of an attempt that never reported, decided by the effective
/// policy the Waking itself recorded rather than by any current declaration.
fn ambiguity_of(recorded: &Recorded, waking: &Waking) -> WhyAmbiguity {
    let decision =
        giwri_engine::ReplayDecision::of(giwri_engine::AmbiguousWaking::of_record(waking));
    let fragment = recorded
        .fragments
        .iter()
        .find(|fragment| fragment.waking() == waking.waking())
        .map(fragment_of);
    WhyAmbiguity {
        ambiguous_retry: decision.policy().keyword().to_owned(),
        replays: decision.replays(),
        successor_ordinal: decision
            .fencing()
            .map(giwri_engine::AttemptCoordinates::ordinal),
        statement: decision.to_string(),
        no_fragment: fragment.is_none().then(|| no_fragment(waking)),
        fragment,
    }
}

/// What one recorded fragment says.
fn fragment_of(fragment: &StdioFragment) -> WhyFragment {
    let (observed_at_utc_ms, clock_quality) = observation_timestamp_parts(fragment.observed_at());
    WhyFragment {
        record: fragment.id().to_string(),
        observed_at_utc_ms,
        clock_quality,
        stdout: stream_of(fragment.stdio().stdout()),
        stderr: stream_of(fragment.stdio().stderr()),
    }
}

/// Why an ambiguous attempt left no diagnostic fragment, read from the capture
/// modes the Waking itself recorded rather than from a guess.
fn no_fragment(waking: &Waking) -> String {
    let envelope = waking.envelope();
    if envelope.stdout() == giwri_engine::StreamEnvelope::Uncaptured
        && envelope.stderr() == giwri_engine::StreamEnvelope::Uncaptured
    {
        "no fragment survived: this attempt's streams were drained by readers that died \
         with the engine, which is the ordinary case for a Waking lost to engine death"
            .to_owned()
    } else {
        "no fragment survived: this attempt's streams were drained by readers that died \
         with the engine, so whatever a declared slot would have claimed was never observed"
            .to_owned()
    }
}

/// The exact Runtime realization `waking` recorded as having actually used,
/// joined against the `RuntimeResolution`/`RuntimeResolutionResult` history
/// alone — never re-derived from the current Ritual document.
fn runtime_of(recorded: &Recorded, waking: &Waking) -> WhyRuntime {
    let result_id = waking.runtime_resolution_result();
    let Some(result) = recorded.runtime_resolution_result(result_id) else {
        return WhyRuntime {
            runtime_resolution_result: result_id.to_string(),
            status: "unknown".to_owned(),
            resolution_authorized_at_utc_ms: None,
            resolution_clock_quality: None,
            result_observed_at_utc_ms: None,
            result_clock_quality: None,
            resolution: None,
            runtime_name: None,
            runtime_definition: None,
            provider: None,
            realization_class: None,
            identity: None,
            platform: BTreeMap::new(),
            provenance: BTreeMap::new(),
            failure_code: None,
        };
    };
    let resolution = recorded.runtime_resolution(result.resolution());
    let (resolution_authorized_at_utc_ms, resolution_clock_quality) =
        observation_timestamp_parts(resolution.map(RuntimeResolution::authorized_at));
    let (result_observed_at_utc_ms, result_clock_quality) =
        observation_timestamp_parts(Some(result.observed_at()));
    let mut answer = WhyRuntime {
        runtime_resolution_result: result_id.to_string(),
        status: result.outcome().keyword().to_owned(),
        resolution_authorized_at_utc_ms,
        resolution_clock_quality,
        result_observed_at_utc_ms,
        result_clock_quality,
        resolution: Some(result.resolution().to_string()),
        runtime_name: resolution.map(|r| r.runtime().as_str().to_owned()),
        runtime_definition: resolution.map(|r| r.runtime_definition().to_string()),
        provider: resolution.map(|r| r.provider().as_str().to_owned()),
        realization_class: None,
        identity: None,
        platform: BTreeMap::new(),
        provenance: BTreeMap::new(),
        failure_code: None,
    };
    match result.outcome() {
        ResolutionOutcome::Resolved(facts) => {
            answer.realization_class = Some(facts.class().as_str().to_owned());
            answer.identity = Some(identity_of(facts.identity()));
            answer.platform = facts_map(facts.platform());
            answer.provenance = facts_map(facts.provenance());
        }
        ResolutionOutcome::Failed(refusal) => {
            answer.failure_code = Some(refusal.code().as_str().to_owned());
            answer.provenance = facts_map(refusal.provenance());
        }
    }
    answer
}

/// A weak-enforcement warning, present exactly when `sandbox` names a
/// realization with no kernel-enforced isolation.
fn weak_warning_of(sandbox: giwri_sandbox::SandboxKind) -> Option<String> {
    match sandbox {
        giwri_sandbox::SandboxKind::Unsandboxed => Some(
            "this attempt ran under the weak, unsandboxed bootstrap Runtime realization: GIWRI \
             enforces no kernel isolation for it, and least-authority secret/credential \
             separation is not guaranteed"
                .to_owned(),
        ),
        giwri_sandbox::SandboxKind::LinuxNamespaces => None,
    }
}

fn envelope_of(waking: &Waking) -> WhyEnvelope {
    let envelope = waking.envelope();
    WhyEnvelope {
        scopes: envelope
            .scopes()
            .iter()
            .map(|scope| WhyScope {
                kind: scope.kind().keyword().to_owned(),
                path: scope.path().as_node().to_owned(),
            })
            .collect(),
        network: envelope.network().keyword().to_owned(),
        ceilings: ceilings_of(envelope.ceilings()),
        ambiguous_retry: waking.ambiguous_retry().keyword().to_owned(),
        sandbox: waking.sandbox().keyword().to_owned(),
        stdout: stream_envelope_of(envelope.ceilings().stdout_bytes()),
        stderr: stream_envelope_of(envelope.ceilings().stderr_bytes()),
    }
}

/// One stream's process-visible mode, derived from the same ceiling the
/// explanation states.
///
/// The pairing of a stream's mode with its byte ceiling is decided in exactly
/// one place, and it is not this one: `giwri_engine::WakingEnvelope::stdout()`
/// and `stderr()` are `StreamEnvelope::of_ceiling(ceilings.stdout_bytes())`.
/// This reads that decision through the same function over the same ceiling
/// rather than taking the mode from one accessor and the bytes from another,
/// so `why` cannot render a stream as `captured` with no ceiling to name or
/// attach a ceiling to an `uncaptured` one — there is no second derivation to
/// disagree with the first.
fn stream_envelope_of(limit_bytes: Option<u64>) -> WhyStreamEnvelope {
    WhyStreamEnvelope {
        mode: giwri_engine::StreamEnvelope::of_ceiling(limit_bytes)
            .keyword()
            .to_owned(),
    }
}

/// The recorded ceilings, rendered as history states them.
fn ceilings_of(ceilings: &giwri_engine::EffectiveResourceCeilings) -> WhyCeilings {
    WhyCeilings {
        wall_clock_ms: u64::try_from(ceilings.wall_clock().as_millis()).unwrap_or(u64::MAX),
        stdout_bytes: ceilings.stdout_bytes(),
        stderr_bytes: ceilings.stderr_bytes(),
        core_file_bytes: ceilings.core_file_bytes(),
        core_file_status: ceilings.core_file_status().keyword().to_owned(),
        scratch_bytes: ceilings.scratch().bytes(),
        scratch_entries: ceilings.scratch().entries(),
        scratch_status: ceilings.scratch_status().keyword().to_owned(),
    }
}

/// What one recorded stream fact says, including what its absences mean.
fn stream_of(fact: &giwri_engine::StreamFact) -> WhyStream {
    WhyStream {
        mode: fact.mode().keyword().to_owned(),
        complete: fact.complete(),
        truncated: fact.truncated(),
        retained_bytes: fact.retained_bytes(),
        limit_bytes: fact.limit_bytes(),
        head: fact.head().map(|digest| digest.to_string()),
        tail: fact.tail().map(|digest| digest.to_string()),
        statement: stream_statement(fact),
    }
}

/// The engine's own account of one stream, so a reader is never left inferring
/// what an absence meant.
fn stream_statement(fact: &giwri_engine::StreamFact) -> String {
    match fact.mode() {
        giwri_engine::CaptureRetention::Semantic if fact.head().is_some() => {
            if fact.retained_bytes() == 0 {
                "a declared slot claimed this stream and it said nothing, which is the empty \
                 value of its declared kind rather than a contract failure"
                    .to_owned()
            } else {
                format!(
                    "a declared slot claimed this stream, and its {} bytes are the value",
                    fact.retained_bytes()
                )
            }
        }
        giwri_engine::CaptureRetention::Semantic => {
            "a declared slot claimed this stream and it produced no value; a semantic capture is \
             exact or failed, and whatever was held is failure evidence only"
                .to_owned()
        }
        giwri_engine::CaptureRetention::Diagnostic if fact.head().is_some() => format!(
            "no slot claimed this stream, and {} bytes of it were kept as failure evidence{}",
            fact.retained_bytes(),
            if fact.tail().is_some() {
                "; the head and the tail are separate values, and what was between them is gone"
            } else {
                ""
            }
        ),
        giwri_engine::CaptureRetention::Diagnostic => {
            "no slot claimed this stream; it was drained and nothing was kept -- either the \
             attempt resolved, or its evidence retention keeps none"
                .to_owned()
        }
        giwri_engine::CaptureRetention::Discard => {
            "no slot claimed this stream, and the effective diagnostic-capture policy is \
             'discard': it was drained under the same discipline and nothing was written down"
                .to_owned()
        }
    }
}

/// Answers `why waking <waking-id>` from the recorded facts of that attempt.
///
/// # Errors
///
/// Returns [`GiwriError`] when the identity is unreadable, names no recorded
/// Waking, or names a recorded fact of another family.
pub fn explain_waking(recorded: &Recorded, value: &str) -> Result<WhyWaking, GiwriError> {
    let id = resolve_waking(recorded, value)?;
    let waking = recorded
        .wakings
        .iter()
        .find(|record| record.waking() == id)
        .expect("resolve_waking answered only for an attempt a recorded Waking names");
    let evidence = recorded.evidence_of(id);
    let resolved = waking.resolved_input_set();
    let input_set_observed_at = recorded
        .input_sets
        .iter()
        .find(|set| set.id() == resolved)
        .and_then(giwri_engine::ResolvedInputSet::observed_at);
    let (resolved_input_set_observed_at_utc_ms, resolved_input_set_clock_quality) =
        observation_timestamp_parts(input_set_observed_at);
    let authorized_at = waking.authorized_at();
    Ok(WhyWaking {
        waking: id.to_string(),
        record: waking.id().to_string(),
        activation: waking.activation().to_string(),
        summon: waking.summon().as_str().to_owned(),
        continuation: waking.continuation().to_string(),
        executor: waking.executor().to_string(),
        authorized_at_utc_ms: Some(authorized_at.utc_ms()),
        authorization_clock_quality: Some(clock_quality_keyword(authorized_at.clock()).to_owned()),
        effective_uid: waking.effective_uid(),
        effective_gid: waking.effective_gid(),
        attempt_ordinal: waking.coordinates().ordinal(),
        previous_waking: waking
            .coordinates()
            .previous()
            .map(|previous| previous.to_string()),
        resolved_input_set: resolved.to_string(),
        resolved_input_set_observed_at_utc_ms,
        resolved_input_set_clock_quality,
        inputs: recorded
            .input_sets
            .iter()
            .find(|set| set.id() == resolved)
            .map(|set| set.inputs().iter().map(input_of).collect()),
        envelope: envelope_of(waking),
        runtime: runtime_of(recorded, waking),
        weak_warning: weak_warning_of(waking.sandbox()),
        result: evidence.map(result_of),
        // Absence of a result is the one thing nothing may be inferred from,
        // so it becomes the recorded ambiguity rather than a missing field.
        ambiguity: match evidence {
            Some(_) => None,
            None => Some(ambiguity_of(recorded, waking)),
        },
    })
}

fn conflict_summary(recorded: &Recorded, activation: ActivationId) -> Option<WhyConflictSummary> {
    recorded
        .conflicts
        .iter()
        .find(|conflict| conflict.activation() == activation)
        .map(|conflict| {
            let (observed_at_utc_ms, clock_quality) =
                observation_timestamp_parts(conflict.observed_at());
            WhyConflictSummary {
                record: conflict.id().to_string(),
                nodes: conflict
                    .witness()
                    .overlaps()
                    .iter()
                    .map(|overlap| overlap.overlap().node().as_node().to_owned())
                    .collect(),
                observed_at_utc_ms,
                clock_quality,
            }
        })
}

/// Answers `why activation <activation-id>`: the frontier row its recorded
/// facts place it on, and every attempt beneath it.
///
/// # Errors
///
/// Returns [`GiwriError`] when the identity is unreadable, names no recorded
/// Activation, or names a recorded fact of another family.
pub fn explain_activation(recorded: &Recorded, value: &str) -> Result<WhyActivation, GiwriError> {
    let id = resolve_activation(recorded, RecordedQuestion::Activation.location(), value)?;
    let state = recorded.frontier.of(id);
    let activation_record = recorded
        .activations
        .iter()
        .find(|activation| activation.activation_id() == id);
    let observed_at = activation_record.and_then(ActivationRecord::observed_at);
    let terminal_observed_at = recorded
        .terminals
        .iter()
        .find(|terminal| terminal.activation() == id)
        .and_then(giwri_engine::TerminalDisposition::observed_at);
    let (terminal_observed_at_utc_ms, terminal_clock_quality) =
        observation_timestamp_parts(terminal_observed_at);
    let provenance = activation_record
        .map(|activation| activation_provenance(recorded, activation))
        .transpose()?;
    Ok(WhyActivation {
        activation: id.to_string(),
        observed_at_utc_ms: observed_at.map(ObservationTimestamp::utc_ms),
        clock_quality: observed_at.map(|time| clock_quality_keyword(time.clock()).to_owned()),
        terminal_observed_at_utc_ms,
        terminal_clock_quality,
        state: state.keyword().to_owned(),
        statement: state.to_string(),
        terminal: state.is_terminal(),
        authorizes_attempt: state.authorizes_attempt(),
        attempts: recorded
            .attempts_at(id)
            .into_iter()
            .map(|waking| WhyAttempt {
                ordinal: waking.coordinates().ordinal(),
                waking: waking.waking().to_string(),
                authorized_at_utc_ms: Some(waking.authorized_at().utc_ms()),
                authorization_clock_quality: Some(
                    clock_quality_keyword(waking.authorized_at().clock()).to_owned(),
                ),
                result_observed_at_utc_ms: recorded
                    .evidence_of(waking.waking())
                    .map(|evidence| evidence.observed_at().utc_ms()),
                result_clock_quality: recorded.evidence_of(waking.waking()).map(|evidence| {
                    clock_quality_keyword(evidence.observed_at().clock()).to_owned()
                }),
                previous_waking: waking
                    .coordinates()
                    .previous()
                    .map(|previous| previous.to_string()),
                disposition: recorded
                    .evidence_of(waking.waking())
                    .map(|evidence| evidence.disposition().key().to_owned()),
            })
            .collect(),
        resolution: recorded
            .resolutions
            .iter()
            .find(|resolution| resolution.activation() == id)
            .map(|resolution| {
                let (observed_at_utc_ms, clock_quality) =
                    observation_timestamp_parts(resolution.observed_at());
                WhyResolution {
                    record: resolution.id().to_string(),
                    basis_kind: resolution.basis().keyword().to_owned(),
                    basis: resolution.basis().to_string(),
                    observed_at_utc_ms,
                    clock_quality,
                }
            }),
        reuse: recorded
            .reuse_decisions
            .iter()
            .find(|decision| decision.activation() == id)
            .map(why_reuse),
        conflict: conflict_summary(recorded, id),
        provenance,
    })
}

fn activation_provenance(
    recorded: &Recorded,
    activation: &ActivationRecord,
) -> Result<WhyActivationProvenance, GiwriError> {
    let continuation = recorded
        .continuations
        .iter()
        .find(|continuation| continuation.id() == activation.continuation())
        .ok_or_else(|| corrupt_provenance("why.activation", "Activation names no continuation"))?;
    let instance_id = continuation.graph_instance();
    let graph_instance = recorded
        .graph_instances
        .iter()
        .find(|instance| instance.id() == instance_id)
        .ok_or_else(|| {
            corrupt_provenance("why.activation", "continuation names no GraphInstance")
        })?;
    let convert_edge = |edge: &giwri_engine::ActivationEdgeOrigin| WhyActivationEdge {
        producer: edge.producer().as_str().to_owned(),
        producer_kind: match edge.producer_kind() {
            ProducerKind::Summon => "summon",
            ProducerKind::Gather => "gather",
        }
        .to_owned(),
        source_activation: edge.source_activation().map(|source| source.to_string()),
        activated: edge.activated(),
    };
    let (origin, selected, selection, incoming_edges) = match activation.origin() {
        ActivationOrigin::Entry {
            selected,
            selection,
        } => (
            "entry",
            Some(*selected),
            Some(
                match selection {
                    giwri_engine::EntrySelectionSource::Explicit => "explicit",
                    giwri_engine::EntrySelectionSource::AutomaticSoleEntry => {
                        "automatic_sole_entry"
                    }
                }
                .to_owned(),
            ),
            Vec::new(),
        ),
        ActivationOrigin::IncomingEdges(edges) => (
            "incoming_edges",
            None,
            None,
            edges.iter().map(convert_edge).collect(),
        ),
        ActivationOrigin::Admission(_) => ("admission", None, None, Vec::new()),
    };
    if let ActivationOrigin::IncomingEdges(edges) = activation.origin() {
        for edge in edges {
            if let Some(source) = edge.source_activation()
                && !recorded.activations.iter().any(|candidate| {
                    candidate.activation_id() == source
                        && recorded.continuations.iter().any(|candidate_continuation| {
                            candidate_continuation.id() == candidate.continuation()
                                && candidate_continuation.graph_instance() == instance_id
                        })
                })
            {
                return Err(corrupt_provenance(
                    "why.activation",
                    "incoming edge names no predecessor Activation in this continuation",
                ));
            }
        }
    }
    Ok(WhyActivationProvenance {
        graph_instance: graph_instance.id().to_string(),
        continuation: continuation.id().to_string(),
        summon: activation.summon().as_str().to_owned(),
        origin: origin.to_owned(),
        selected,
        selection,
        incoming_edges,
        obligations: activation
            .obligations()
            .iter()
            .map(|id| why_activation_obligation(recorded, *id))
            .collect::<Result<_, _>>()?,
        join_decision: recorded.join_decisions.iter().find_map(|decision| {
            matches!(
                decision.outcome(),
                giwri_engine::JoinDecisionOutcome::Eligible { activation: joined }
                    if *joined == activation.activation_id()
            )
            .then(|| decision.id().to_string())
        }),
        loop_visit: activation
            .loop_visit()
            .map(|id| why_loop_visit(recorded, id))
            .transpose()?,
        exhaustions: why_route_exhaustions(recorded, activation.activation_id())?,
        admission: recorded.admission_of(activation.id()),
    })
}

fn why_activation_obligation(
    recorded: &Recorded,
    id: RecordId,
) -> Result<WhyActivationObligation, GiwriError> {
    let obligation = recorded
        .edge_obligations
        .iter()
        .find(|obligation| obligation.id() == id)
        .ok_or_else(|| {
            corrupt_provenance("why.activation", "Activation names no EdgeObligation")
        })?;
    let route_decision = match obligation.origin() {
        EdgeObligationOrigin::InitialEntry { .. } => None,
        EdgeObligationOrigin::RouteDecision { decision } => {
            let decision = recorded
                .route_decisions
                .iter()
                .find(|candidate| candidate.id() == decision)
                .ok_or_else(|| {
                    corrupt_provenance("why.activation", "EdgeObligation names no RouteDecision")
                })?;
            Some(why_route_decision(decision)?)
        }
    };
    Ok(WhyActivationObligation {
        record: obligation.id().to_string(),
        source: obligation.source().map(|source| source.as_str().to_owned()),
        target: obligation.target().as_str().to_owned(),
        visit: obligation.visit().map(|visit| visit.to_string()),
        cohort: obligation.cohort().map(|cohort| cohort.to_string()),
        bindings: obligation
            .bindings()
            .iter()
            .map(|binding| WhyObligationBinding {
                destination: match binding.destination() {
                    EdgeBindingDestination::View { target, access } => {
                        format!("{} {target}", access.keyword())
                    }
                    EdgeBindingDestination::Environment(name) => {
                        format!("environment {name}")
                    }
                    EdgeBindingDestination::Stdin => "stdin".to_owned(),
                },
                source: match binding.source() {
                    EdgeBindingSourceReference::InvocationArgument {
                        invocation_values,
                        argument,
                    } => format!("invocation argument {argument} ({invocation_values})"),
                    EdgeBindingSourceReference::VisitValue { visit, value } => {
                        format!("visit {visit} value {value:?}")
                    }
                    EdgeBindingSourceReference::ActivationResolution { resolution, slot } => {
                        format!("resolution {resolution} slot {slot}")
                    }
                    EdgeBindingSourceReference::Capture { capture } => {
                        format!("Capture {capture}")
                    }
                    EdgeBindingSourceReference::Evidence {
                        waking_result,
                        slot,
                    } => format!("WakingResult {waking_result} evidence slot {slot}"),
                },
            })
            .collect(),
        route_decision,
    })
}

fn why_route_decision(decision: &RouteDecisionRecord) -> Result<WhyRouteDecision, GiwriError> {
    let (matching, disposition, matched_rules) = match decision.matching() {
        RouteDecisionMatch::Rules(rules) => ("rules", None, decode_rule_identities(rules)?),
        RouteDecisionMatch::Fallback(rule) => (
            "fallback",
            None,
            decode_rule_identities(std::slice::from_ref(rule))?,
        ),
        RouteDecisionMatch::NoMatch => ("no_match", None, Vec::new()),
        RouteDecisionMatch::PolicyDisposition {
            disposition,
            targets: _,
        } => (
            "policy_disposition",
            Some(disposition.key().to_owned()),
            Vec::new(),
        ),
    };
    Ok(WhyRouteDecision {
        record: decision.id().to_string(),
        route_site: decision.route_site().as_str().to_owned(),
        terminal_fate: decision.terminal_fate().to_string(),
        matching: matching.to_owned(),
        disposition,
        matched_rules,
        evaluated_facts: decision
            .evaluated_facts()
            .iter()
            .map(why_evaluated_route_fact)
            .collect(),
        requested_targets: decision
            .requested_targets()
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect(),
        admitted_targets: decision
            .admitted_targets()
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect(),
        waking_result: decision.waking_result().map(|id| id.to_string()),
    })
}

fn why_route_exhaustions(
    recorded: &Recorded,
    source: ActivationId,
) -> Result<Vec<WhyRouteExhaustion>, GiwriError> {
    let mut source_decision_keys = std::collections::HashSet::new();
    for decision in recorded
        .route_decisions
        .iter()
        .filter(|decision| decision.source_activation() == source)
    {
        if !source_decision_keys.insert(decision.causal_key()) {
            return Err(corrupt_provenance(
                "why.activation",
                "source Activation has competing RouteDecision claims for one causal key",
            ));
        }
    }
    recorded
        .terminal_occurrences
        .iter()
        .filter_map(|occurrence| {
            let TerminalOccurrenceCause::ExhaustedRoute { decision } = occurrence.cause() else {
                return None;
            };
            Some((occurrence, decision))
        })
        .filter_map(|(occurrence, decision_id)| {
            let decision = recorded
                .route_decisions
                .iter()
                .find(|decision| decision.id() == decision_id);
            match decision {
                Some(decision) if decision.source_activation() == source => {
                    Some(Ok((occurrence, decision)))
                }
                Some(_) => None,
                None => Some(Err(corrupt_provenance(
                    "why.activation",
                    "exhaustion occurrence names no RouteDecision",
                ))),
            }
        })
        .map(|result| {
            let (occurrence, decision) = result?;
            let requested_target = match occurrence.path() {
                TerminalOccurrencePath::RequestedEdge {
                    decision: path_decision,
                    target,
                } if *path_decision == decision.id() => target,
                _ => {
                    return Err(corrupt_provenance(
                        "why.activation",
                        "exhaustion occurrence has no matching requested back edge",
                    ));
                }
            };
            let visit_id = occurrence.visit().ok_or_else(|| {
                corrupt_provenance("why.activation", "exhaustion occurrence has no LoopVisit")
            })?;
            let visit = recorded
                .loop_visits
                .iter()
                .find(|visit| visit.id() == visit_id)
                .ok_or_else(|| {
                    corrupt_provenance("why.activation", "exhaustion occurrence names no LoopVisit")
                })?;
            if decision.visit() != Some(visit_id)
                || requested_target != visit.cycle_entry()
                || occurrence.category() != giwri_engine::TerminalOccurrenceCategory::Exhausted
            {
                return Err(corrupt_provenance(
                    "why.activation",
                    "exhaustion occurrence disagrees with its RouteDecision or visit ceiling",
                ));
            }
            Ok(WhyRouteExhaustion {
                terminal_occurrence: occurrence.id().to_string(),
                route_decision: decision.id().to_string(),
                route_site: decision.route_site().as_str().to_owned(),
                requested_target: requested_target.as_str().to_owned(),
                cycle_entry: visit.cycle_entry().as_str().to_owned(),
                visit: visit.ordinal(),
                max_visits: visit.budget(),
            })
        })
        .collect()
}

fn decode_rule_identities(
    identities: &[giwri_engine::CanonicalRouteRuleIdentity],
) -> Result<Vec<serde_json::Value>, GiwriError> {
    identities
        .iter()
        .map(|identity| {
            // `CanonicalRouteRuleIdentity` has private bytes and every
            // constructor parses, canonicalizes, and validates them. A
            // decode failure here would mean that type's invariant was
            // broken inside this process, not malformed persisted history;
            // the record decoder already refuses malformed bytes.
            Ok(serde_json::from_slice(identity.as_bytes())
                .expect("a canonical route-rule identity is valid JSON"))
        })
        .collect()
}

fn why_evaluated_route_fact(fact: &EvaluatedRouteFact) -> WhyEvaluatedRouteFact {
    match fact {
        EvaluatedRouteFact::Disposition { fate } => WhyEvaluatedRouteFact {
            kind: "disposition".to_owned(),
            source: fate.to_string(),
            member: None,
            selector: None,
        },
        EvaluatedRouteFact::TerminalDetail { source, member } => WhyEvaluatedRouteFact {
            kind: "terminal_detail".to_owned(),
            source: source.to_string(),
            member: member.map(|member| format!("{member:?}")),
            selector: None,
        },
        EvaluatedRouteFact::Attempt { waking_result } => WhyEvaluatedRouteFact {
            kind: "attempt".to_owned(),
            source: waking_result.to_string(),
            member: None,
            selector: None,
        },
        EvaluatedRouteFact::Value(selector) => {
            let (kind, source, selector) = match selector {
                RouteValueSelector::Invocation {
                    invocation_values,
                    argument,
                    fields,
                } => (
                    "invocation_value",
                    invocation_values.to_string(),
                    format!("{argument}{}", display_fields(fields)),
                ),
                RouteValueSelector::Visit {
                    visit,
                    value,
                    fields,
                } => (
                    "visit_value",
                    visit.to_string(),
                    format!("{value:?}{}", display_fields(fields)),
                ),
                RouteValueSelector::Resolution {
                    resolution,
                    slot,
                    fields,
                } => (
                    "resolution_value",
                    resolution.to_string(),
                    format!("{slot}{}", display_fields(fields)),
                ),
            };
            WhyEvaluatedRouteFact {
                kind: kind.to_owned(),
                source,
                member: None,
                selector: Some(selector),
            }
        }
    }
}

fn display_fields(fields: &[giwri_grammar::Name]) -> String {
    fields.iter().fold(String::new(), |mut path, field| {
        path.push('.');
        path.push_str(field.as_str());
        path
    })
}

fn why_loop_visit(recorded: &Recorded, id: RecordId) -> Result<WhyLoopVisit, GiwriError> {
    let visit = recorded
        .loop_visits
        .iter()
        .find(|visit| visit.id() == id)
        .ok_or_else(|| corrupt_provenance("why.activation", "Activation names no LoopVisit"))?;
    let previous = visit.previous();
    Ok(WhyLoopVisit {
        record: visit.id().to_string(),
        scope_continuation: visit.scope_continuation().to_string(),
        cycle_entry: visit.cycle_entry().as_str().to_owned(),
        ordinal: visit.ordinal(),
        budget: visit.budget(),
        previous_visit: previous.map(|previous| previous.visit().to_string()),
        back_edge_decision: previous.map(|previous| previous.back_edge_decision().to_string()),
        carries: visit
            .carries()
            .iter()
            .map(|carry| {
                let origin = match carry.origin().source() {
                    LoopCarryValueOrigin::ProjectCapture {
                        graph_instance,
                        capture,
                    } => WhyLoopCarryOrigin::ProjectCapture {
                        graph_instance: graph_instance.to_string(),
                        capture: capture.to_string(),
                    },
                    LoopCarryValueOrigin::InvocationArgument {
                        invocation_values,
                        argument,
                    } => WhyLoopCarryOrigin::InvocationArgument {
                        invocation_values: invocation_values.to_string(),
                        argument: argument.as_str().to_owned(),
                    },
                    LoopCarryValueOrigin::ActivationResolution {
                        resolution,
                        slot,
                        visit,
                    } => WhyLoopCarryOrigin::ActivationResolution {
                        resolution: resolution.to_string(),
                        slot: slot.as_str().to_owned(),
                        visit: visit.to_string(),
                    },
                };
                WhyLoopCarry {
                    name: carry.name().as_str().to_owned(),
                    value: carry.value().to_string(),
                    stage: match carry.origin().stage() {
                        LoopCarryStage::First => "first",
                        LoopCarryStage::Next => "next",
                    }
                    .to_owned(),
                    origin,
                }
            })
            .collect(),
    })
}

/// Resolve the immutable root and all the Activations it owns using retained
/// history and CAS only. The current Ritual path is never consulted.
pub fn explain_graph_instance(
    recorded: &Recorded,
    value: &str,
) -> Result<WhyGraphInstance, GiwriError> {
    let location = RecordedQuestion::GraphInstance.location();
    let (id, instance) = resolve_graph_instance(recorded, value, location)?;
    validate_revision_association(recorded, instance, location)?;
    let (continuation, capture) = graph_instance_links(recorded, id, instance, location)?;
    let root_invocations: Vec<_> = recorded
        .invocation_values
        .iter()
        .filter(|record| {
            record.graph_instance() == id && record.continuation() == continuation.id()
        })
        .collect();
    if root_invocations.len() > 1 {
        return Err(corrupt_provenance(
            location,
            "GraphInstance root has multiple matching InvocationValues facts",
        ));
    }
    let (definition_text, configuration_text) = pinned_instance_text(recorded, instance, location)?;
    let invocation_arguments = load_graph_instance_invocation_arguments(
        recorded,
        root_invocations.first().copied(),
        location,
    )?;
    let branch_recoveries = giwri_engine::reconstruct_branches_from_snapshot(
        recorded.content.as_ref(),
        &recorded.snapshot,
        id,
        &Promised::nothing(),
    )
    .map_err(|error| unreadable(location, &error))?;
    let branches = branch_recoveries
        .iter()
        .map(|branch| graph_instance_branch(recorded, branch))
        .collect::<Result<Vec<_>, _>>()?;
    let continuations = graph_instance_continuations(recorded, id, &branches);
    // Preserve the existing compact field for an unbranched, root-only run.
    // Once a child exists, an Activation's lifecycle is a property of a
    // selected branch, so the branch-scoped projections are the only truthful
    // place to render it.
    let activations = if branches.len() == 1 && branches[0].lineage.len() == 1 {
        branches[0].activations.clone()
    } else {
        Vec::new()
    };
    let started_at = instance.started_at();
    let admission_capture_observed_at = capture.authority().timestamp();
    Ok(WhyGraphInstance {
        graph_instance: id.to_string(),
        continuation: continuation.id().to_string(),
        started_at_utc_ms: started_at.utc_ms(),
        clock_quality: clock_quality_keyword(started_at.clock()).to_owned(),
        executor_profile: instance.executor_profile().to_owned(),
        giwri_version: instance.giwri_version().to_owned(),
        project: capture.authority().project().to_string(),
        admission_capture: capture.id().to_string(),
        admission_tree: capture.tree().to_string(),
        admission_capture_observed_at_utc_ms: Some(admission_capture_observed_at.utc_ms()),
        admission_capture_clock_quality: Some(
            clock_quality_keyword(admission_capture_observed_at.clock()).to_owned(),
        ),
        definition_text: WhyPinnedContent {
            identity: instance.definition_text().to_string(),
            content: definition_text,
        },
        normalized_ritual: digest_spelling(instance.normalized_ritual()),
        normalized_fault_overlay: digest_spelling(instance.normalized_fault_overlay()),
        normalized_run_metadata: digest_spelling(instance.normalized_run_metadata()),
        elaborated_graph: digest_spelling(instance.elaborated_graph()),
        effective_configuration: WhyPinnedContent {
            identity: instance.effective_configuration().to_string(),
            content: configuration_text,
        },
        invocation_arguments,
        source: why_graph_instance_source(instance.source()),
        ritual_revision: instance
            .ritual_revision()
            .map(|revision| revision.to_string()),
        continuations,
        branches,
        activations,
    })
}

/// Reconstructs the typed outcome of a complete `GraphInstance`, keeping each
/// selected leaf continuation as a separate branch in the report.
pub fn explain_graph_instance_outcome(
    recorded: &Recorded,
    value: &str,
    project_root: &std::path::Path,
) -> Result<GraphInstanceOutcomeReport, GiwriError> {
    let (id, instance, branches) = instance_branches(recorded, value, "report.graph-instance")?;
    if instance.is_consumer_declared() {
        // Plan §6: a consumer-declared branch's leaves and frontier are
        // derived from its facts under the pinned plan, never read off
        // producer-routed terminal occurrences, which it does not write.
        let mut leaf_outcomes = Vec::with_capacity(branches.len());
        let content = recorded.content.as_ref();
        for branch in &branches {
            let outcome = consumer_branch_outcome(content, branch, project_root)?;
            leaf_outcomes.push(LeafOutcomeReport {
                leaf_continuation: continuation_record_id(branch.continuation()).to_string(),
                outcome,
            });
        }
        let outcomes: Vec<_> = leaf_outcomes
            .iter()
            .map(|leaf| leaf.outcome.clone())
            .collect();
        return Ok(GraphInstanceOutcomeReport {
            graph_instance: id.to_string(),
            outcome: crate::awaken_command::OutcomeReport::of_consumer_branches(&outcomes),
            branches: leaf_outcomes,
        });
    }
    let leaf_outcomes = branches
        .iter()
        .map(|branch| LeafOutcomeReport {
            leaf_continuation: continuation_record_id(branch.continuation()).to_string(),
            outcome: crate::awaken_command::OutcomeReport::from_branch(branch),
        })
        .collect();
    Ok(GraphInstanceOutcomeReport {
        graph_instance: id.to_string(),
        outcome: crate::awaken_command::OutcomeReport::from_branches(&branches),
        branches: leaf_outcomes,
    })
}

/// One named `GraphInstance`, checked as `report` checks it, and every
/// selected leaf branch of it from the one snapshot `recorded` read.
fn instance_branches<'a>(
    recorded: &'a Recorded,
    value: &str,
    location: &str,
) -> Result<
    (
        RecordId,
        &'a GraphInstanceRecord,
        Vec<giwri_engine::BranchRecovery>,
    ),
    GiwriError,
> {
    let (id, instance) = resolve_graph_instance(recorded, value, location)?;
    validate_revision_association(recorded, instance, location)?;
    let _ = graph_instance_links(recorded, id, instance, location)?;
    let branches = giwri_engine::reconstruct_branches_from_snapshot(
        recorded.content.as_ref(),
        &recorded.snapshot,
        id,
        &Promised::nothing(),
    )
    .map_err(|error| unreadable(location, &error))?;
    Ok((id, instance, branches))
}

fn graph_instance_continuations(
    recorded: &Recorded,
    id: RecordId,
    branches: &[WhyGraphInstanceBranch],
) -> Vec<WhyGraphInstanceContinuation> {
    let mut depth_by_continuation = BTreeMap::new();
    for branch in branches {
        for (depth, continuation) in branch.lineage.iter().enumerate() {
            depth_by_continuation
                .entry(continuation.clone())
                .or_insert(depth);
        }
    }
    let mut continuations: Vec<_> = recorded
        .continuations
        .iter()
        .filter(|record| record.graph_instance() == id)
        .map(|record| WhyGraphInstanceContinuation {
            continuation: record.id().to_string(),
            max_in_flight: record.max_in_flight(),
            observed_at_utc_ms: record.observed_at().map(ObservationTimestamp::utc_ms),
            clock_quality: record
                .observed_at()
                .map(|time| clock_quality_keyword(time.clock()).to_owned()),
            parent: record.parent().map(|parent| parent.to_string()),
            frontier: record
                .frontier()
                .map(|records| records.iter().map(ToString::to_string).collect()),
        })
        .collect();
    continuations.sort_by(|left, right| {
        depth_by_continuation
            .get(&left.continuation)
            .cmp(&depth_by_continuation.get(&right.continuation))
            .then_with(|| left.continuation.cmp(&right.continuation))
    });
    continuations
}

fn load_graph_instance_invocation_arguments(
    recorded: &Recorded,
    record: Option<&InvocationValuesRecord>,
    location: &str,
) -> Result<Vec<WhyInvocationArgument>, GiwriError> {
    record.map_or_else(
        || Ok(Vec::new()),
        |record| {
            record
                .arguments()
                .iter()
                .map(|argument| {
                    let bytes = recorded.content.load(&argument.value()).map_err(|error| {
                        unreadable(location, &giwri_engine::RecoveryFailure::Storage(error))
                    })?;
                    let value = CanonicalJson::parse(&bytes).map_err(|error| {
                        corrupt_provenance(
                            location,
                            &format!(
                                "pinned invocation argument '{}' is not canonical JSON: {error}",
                                argument.name()
                            ),
                        )
                    })?;
                    if value.to_canonical_bytes() != bytes {
                        return Err(corrupt_provenance(
                            location,
                            &format!(
                                "pinned invocation argument '{}' is not canonically encoded",
                                argument.name()
                            ),
                        ));
                    }
                    Ok(WhyInvocationArgument {
                        name: argument.name().as_str().to_owned(),
                        json: String::from_utf8(bytes).expect(
                            "the parsed and byte-for-byte canonical JSON value is valid UTF-8",
                        ),
                        origin: argument.origin().keyword().to_owned(),
                    })
                })
                .collect()
        },
    )
}

mod admission;
mod overlay;
pub(crate) use overlay::run_graph_overlay_anchored;

/// How text output names the pins a consumer-declared instance has none of.
const CONSUMER_SURFACE: &str = "consumer-declared";

#[expect(
    clippy::manual_map,
    reason = "the explicit Some/None match keeps both persisted optional digest shapes in coverage"
)]
fn digest_spelling(digest: Option<ContentDigest>) -> Option<String> {
    match digest {
        Some(digest) => Some(digest.to_string()),
        None => None,
    }
}

fn resolve_graph_instance<'a>(
    recorded: &'a Recorded,
    value: &str,
    location: &str,
) -> Result<(RecordId, &'a GraphInstanceRecord), GiwriError> {
    let id = value.parse::<RecordId>().map_err(|error| {
        GiwriError::from(ExecError::new(
            location,
            ExecErrorKind::MalformedGraphInstanceId {
                value: value.to_owned(),
                detail: error.to_string(),
            },
        ))
    })?;
    if id.kind() != RecordKind::GraphInstance {
        return Err(mismatched(
            location,
            value,
            "GraphInstance",
            id.kind().keyword(),
        ));
    }
    let instance = recorded
        .graph_instances
        .iter()
        .find(|instance| instance.id() == id)
        .ok_or_else(|| {
            GiwriError::from(ExecError::new(
                location,
                ExecErrorKind::UnknownGraphInstance(value.to_owned()),
            ))
        })?;
    Ok((id, instance))
}

fn validate_revision_association(
    recorded: &Recorded,
    instance: &GraphInstanceRecord,
    location: &str,
) -> Result<(), GiwriError> {
    if let Some(revision_id) = instance.ritual_revision() {
        let typed_revision = RitualRevisionId::adopt(location, revision_id)
            .expect("GraphInstanceRecord validates its RitualRevision family on construction");
        let revision = recorded
            .definition_history
            .revision(typed_revision)
            .ok_or_else(|| {
                corrupt_provenance(location, "GraphInstance names no admitted RitualRevision")
            })?;
        let normalized = revision.normalized();
        // A consumer-declared instance pins no normalized Ritual; its
        // identity is derived from the exact text it pinned, through the one
        // identity function, rather than recorded beside it.
        let pinned_ritual = match instance.normalized_ritual() {
            Some(recorded_ritual) => recorded_ritual,
            None => crate::awaken_command::pinned_document(
                &recorded.content,
                instance.definition_text(),
            )
            .map_err(|detail| corrupt_provenance(location, &detail))?
            .0
            .normalized_definition(),
        };
        if normalized.ritual() != pinned_ritual
            || normalized.fault_overlay() != instance.normalized_fault_overlay()
            || normalized.run_metadata() != instance.normalized_run_metadata()
        {
            return Err(corrupt_provenance(
                location,
                "GraphInstance's semantic RitualRevision association does not match its pinned authored domains",
            ));
        }
    }
    Ok(())
}

fn graph_instance_links<'a>(
    recorded: &'a Recorded,
    id: RecordId,
    instance: &GraphInstanceRecord,
    location: &str,
) -> Result<(&'a ExecutionContinuationRecord, &'a CaptureRecord), GiwriError> {
    let roots: Vec<_> = recorded
        .continuations
        .iter()
        .filter(|continuation| {
            continuation.graph_instance() == id
                && continuation.parent().is_none()
                && continuation.frontier().is_none()
        })
        .collect();
    let [continuation] = roots.as_slice() else {
        return Err(corrupt_provenance(
            location,
            "GraphInstance does not have exactly one admitted root continuation",
        ));
    };
    let capture = recorded
        .captures
        .iter()
        .find(|capture| capture.id() == instance.admission_capture())
        .ok_or_else(|| corrupt_provenance(location, "GraphInstance names no admission Capture"))?;
    if capture.tree() != instance.admission_tree()
        || !matches!(
            capture.authority().invocation(),
            InvocationCause::InstanceAdmission { .. }
        )
    {
        return Err(corrupt_provenance(
            location,
            "GraphInstance admission Capture does not agree with its pinned tree and cause",
        ));
    }
    Ok((*continuation, capture))
}

fn pinned_instance_text(
    recorded: &Recorded,
    instance: &GraphInstanceRecord,
    location: &str,
) -> Result<(String, String), GiwriError> {
    let definition = recorded
        .content
        .load(&instance.definition_text())
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    let configuration = recorded
        .content
        .load(&instance.effective_configuration())
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    let definition_text = String::from_utf8(definition)
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    let configuration_text = String::from_utf8(configuration)
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    Ok((definition_text, configuration_text))
}

fn graph_instance_branch(
    recorded: &Recorded,
    branch: &giwri_engine::BranchRecovery,
) -> Result<WhyGraphInstanceBranch, GiwriError> {
    let mut activations = Vec::new();
    for activation in branch.activation_records() {
        let provenance = activation_provenance(recorded, activation)?;
        activations.push(WhyGraphInstanceActivation {
            continuation: activation.continuation().to_string(),
            activation: activation.activation_id().to_string(),
            summon: activation.summon().as_str().to_owned(),
            state: branch
                .frontier()
                .of(activation.activation_id())
                .keyword()
                .to_owned(),
            observed_at_utc_ms: activation.observed_at().map(ObservationTimestamp::utc_ms),
            clock_quality: activation
                .observed_at()
                .map(|time| clock_quality_keyword(time.clock()).to_owned()),
            provenance,
        });
    }
    activations.sort_by(|left, right| left.activation.cmp(&right.activation));

    let segments = branch
        .segments()
        .iter()
        .map(|segment| {
            let records = segment.record_ids();
            let owner = continuation_record_id(segment.continuation());
            let direct_activations = branch
                .activation_records()
                .iter()
                .filter(|activation| {
                    activation.continuation() == owner && records.contains(&activation.id())
                })
                .map(|activation| activation.id().to_string())
                .collect();
            // Recovery admits a Waking to this direct segment only after
            // validating its continuation owner against the segment.
            let wakings = records
                .iter()
                .filter(|id| id.kind() == RecordKind::Waking)
                .map(ToString::to_string)
                .collect();
            WhyContinuationSegment {
                continuation: continuation_record_id(segment.continuation()).to_string(),
                records: records.iter().map(ToString::to_string).collect(),
                activations: direct_activations,
                wakings,
            }
        })
        .collect();
    let lineage = branch
        .segments()
        .iter()
        .map(|segment| continuation_record_id(segment.continuation()).to_string())
        .collect();
    Ok(WhyGraphInstanceBranch {
        leaf: continuation_record_id(branch.continuation()).to_string(),
        lineage,
        segments,
        activations,
    })
}

fn continuation_record_id(continuation: giwri_domain::ExecutionContinuationId) -> RecordId {
    RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("an ExecutionContinuationId is a valid typed record identity")
}

fn why_graph_instance_source(source: &GraphInstanceSource) -> WhyGraphInstanceSource {
    match source {
        GraphInstanceSource::ProjectRelative {
            path,
            captured_kind,
            captured_value,
            matches_loaded_text,
        } => WhyGraphInstanceSource {
            kind: "project_relative".to_owned(),
            path: path.as_str().to_owned(),
            captured_kind: captured_kind.map(|kind| kind.as_str().to_owned()),
            captured_value: captured_value.map(|value| value.to_string()),
            matches_loaded_text: *matches_loaded_text,
        },
        GraphInstanceSource::ExternalLocalPath(path) => WhyGraphInstanceSource {
            kind: "external_local_path".to_owned(),
            path: giwri_engine::source_path_spelling(path),
            captured_kind: None,
            captured_value: None,
            matches_loaded_text: None,
        },
    }
}

fn corrupt_provenance(location: &str, detail: &str) -> GiwriError {
    GiwriError::from(ExecError::new(
        location,
        ExecErrorKind::UnreadableRecordedHistory(detail.to_owned()),
    ))
}

/// One recorded exact-reuse decision, rendered.
fn why_reuse(decision: &ReuseDecision) -> WhyReuse {
    let answer = decision.answer();
    let (observed_at_utc_ms, clock_quality) = observation_timestamp_parts(decision.observed_at());
    WhyReuse {
        record: decision.id().to_string(),
        outcome: answer.outcome().keyword().to_owned(),
        key: decision.key().map(|key| key.to_string()),
        source: answer.source().map(|source| source.to_string()),
        witnesses: match answer {
            giwri_engine::ReuseAnswer::Hit { witnesses, .. } => Some(witnesses),
            giwri_engine::ReuseAnswer::Miss { .. } => None,
        },
        reason: answer.reason().map(|reason| reason.keyword().to_owned()),
        statement: answer.to_string(),
        observed_at_utc_ms,
        clock_quality,
    }
}

/// The Activation one boundary-caused record names, when a boundary
/// Activation caused it at all.
fn boundary_cause(authority: &AuthorityContext) -> Option<(String, ActivationId)> {
    match authority.invocation() {
        InvocationCause::Boundary {
            continuation,
            activation,
        } => Some((continuation.to_string(), *activation)),
        InvocationCause::Direct { .. }
        | InvocationCause::InstanceAdmission { .. }
        | InvocationCause::Workflow { .. } => None,
    }
}

/// The provenance envelope of one boundary crossing, rendered.
fn why_authority(continuation: String, authority: &AuthorityContext) -> WhyAuthority {
    let used = authority.principal();
    WhyAuthority {
        continuation,
        principal: principal_kind_keyword(used.principal().kind()).to_owned(),
        selection_source: selection_source_keyword(used.selection_source()).to_owned(),
        assurance: assurance_keyword(used.assurance()).to_owned(),
        observed_at_utc_ms: Some(authority.timestamp().utc_ms()),
        clock_quality: Some(clock_quality_keyword(authority.timestamp().clock()).to_owned()),
        executor: authority.executor().map(|executor| executor.to_string()),
    }
}

/// Answers `why boundary <activation-id>`: what one engine-side filesystem
/// crossing did at the mutable filesystem, and what it left behind.
///
/// The association is read out of the crossing's own recorded cause. No second
/// record family names it, and none needs to: the cause *is* where a boundary
/// Activation says which operation it performed.
///
/// # Errors
///
/// Returns [`GiwriError`] when the identity is unreadable, names no recorded
/// Activation, names a recorded fact of another family, or names an Activation
/// that crossed no filesystem boundary.
pub fn explain_boundary(recorded: &Recorded, value: &str) -> Result<WhyBoundary, GiwriError> {
    let id = resolve_activation(recorded, RecordedQuestion::Boundary.location(), value)?;
    let state = recorded.frontier.of(id);
    let terminal_observed_at = recorded
        .terminals
        .iter()
        .find(|terminal| terminal.activation() == id)
        .and_then(giwri_engine::TerminalDisposition::observed_at);
    let (terminal_observed_at_utc_ms, terminal_clock_quality) =
        observation_timestamp_parts(terminal_observed_at);

    if let Some((continuation, observation)) = recorded.captures.iter().find_map(|record| {
        boundary_cause(record.authority())
            .filter(|(_, named)| *named == id)
            .map(|(continuation, _)| (continuation, record))
    }) {
        return Ok(WhyBoundary {
            activation: id.to_string(),
            kind: "capture".to_owned(),
            record: observation.id().to_string(),
            state: state.keyword().to_owned(),
            outcome: "observed".to_owned(),
            terminal_observed_at_utc_ms,
            terminal_clock_quality,
            location: observation.source().root().display().to_string(),
            value: observation.tree().to_string(),
            transition: PublishTransition::default(),
            ambiguous: false,
            guidance: None,
            authority: why_authority(continuation, observation.authority()),
            statement: format!(
                "the Activation observed {} and preserved it as {}",
                observation.source().root().display(),
                observation.tree()
            ),
        });
    }

    if let Some((continuation, attempt)) = recorded.attempts.iter().find_map(|attempt| {
        boundary_cause(attempt.authority())
            .filter(|(_, named)| *named == id)
            .map(|(continuation, _)| (continuation, attempt))
    }) {
        let ambiguous = giwri_engine::safe_publish_disposition(attempt.outcome())
            == giwri_grammar::Disposition::PublishAmbiguous;
        return Ok(WhyBoundary {
            activation: id.to_string(),
            kind: "publish".to_owned(),
            record: attempt.id().to_string(),
            state: state.keyword().to_owned(),
            outcome: attempt.outcome().keyword().to_owned(),
            terminal_observed_at_utc_ms,
            terminal_clock_quality,
            location: attempt.destination().root().display().to_string(),
            value: attempt.source().to_string(),
            transition: PublishTransition::of(attempt),
            ambiguous,
            guidance: ambiguous.then(|| AMBIGUITY_GUIDANCE.to_owned()),
            authority: why_authority(continuation, attempt.authority()),
            statement: format!(
                "the Activation published {} to {} in {} mode: {}",
                attempt.source(),
                attempt.destination().root().display(),
                attempt.mode(),
                attempt.outcome()
            ),
        });
    }

    if let Some(answer) = terminal_only_boundary_failure(recorded, id, state.keyword()) {
        return Ok(answer);
    }

    Err(GiwriError::from(ExecError::new(
        RecordedQuestion::Boundary.location(),
        ExecErrorKind::ActivationNotBoundary {
            activation: id.to_string(),
            state: state.keyword(),
        },
    )))
}

/// Whether a terminal disposition is one the boundary dispatcher mints
/// without a Waking — the only dispositions a terminal-only boundary answer
/// may claim.
const fn boundary_failure_disposition(disposition: giwri_grammar::Disposition) -> bool {
    matches!(
        disposition,
        giwri_grammar::Disposition::ExecutionFailed | giwri_grammar::Disposition::PublishAmbiguous
    )
}

/// The explanation a Waking-free failed boundary crossing can still prove.
///
/// A failed Capture records no `CaptureRecord`, and a Publish that cannot
/// reach an outcome records no `PublishAttempt`. Those dispositions are
/// minted without a Waking only by the boundary dispatcher.
///
/// The dispatcher now records a `BoundaryFailure` beside the disposition, so
/// the crossing, where it was aimed, what refused it, what it had established,
/// and whose authority it ran under all survive the process that knew them —
/// and this answer states them. A history recorded before that family existed
/// has only the disposition, and gets the minimal answer below rather than a
/// confident one: an old history must still answer honestly.
fn terminal_only_boundary_failure(
    recorded: &Recorded,
    activation: ActivationId,
    state: &str,
) -> Option<WhyBoundary> {
    if !recorded.attempts_at(activation).is_empty() {
        return None;
    }
    let terminal = recorded.terminals.iter().find(|terminal| {
        terminal.activation() == activation && boundary_failure_disposition(terminal.disposition())
    })?;
    let disposition = terminal.disposition().key();
    if let Some((continuation, detail)) = recorded.boundary_failures.iter().find_map(|failure| {
        boundary_cause(failure.authority())
            .filter(|(_, named)| *named == activation)
            .map(|(continuation, _)| (continuation, failure))
    }) {
        return Some(recorded_boundary_failure(
            continuation,
            detail,
            terminal,
            state,
        ));
    }
    let ambiguous = terminal.disposition() == giwri_grammar::Disposition::PublishAmbiguous;
    Some(WhyBoundary {
        activation: activation.to_string(),
        kind: "boundary".to_owned(),
        record: terminal.id().to_string(),
        state: state.to_owned(),
        outcome: disposition.to_owned(),
        terminal_observed_at_utc_ms: terminal.observed_at().map(ObservationTimestamp::utc_ms),
        terminal_clock_quality: terminal
            .observed_at()
            .map(|time| clock_quality_keyword(time.clock()).to_owned()),
        location: "not recorded".to_owned(),
        value: "not recorded".to_owned(),
        transition: PublishTransition::default(),
        ambiguous,
        guidance: ambiguous.then(|| AMBIGUITY_GUIDANCE.to_owned()),
        authority: WhyAuthority {
            continuation: "not recorded".to_owned(),
            principal: "not recorded".to_owned(),
            selection_source: "not recorded".to_owned(),
            assurance: "not recorded".to_owned(),
            observed_at_utc_ms: None,
            clock_quality: None,
            executor: None,
        },
        statement: format!(
            "failed boundary capture/publish Activation; disposition {disposition}; durable failure detail is not recorded"
        ),
    })
}

/// The answer a recorded `BoundaryFailure` proves, stated in full.
///
/// The disposition still comes from the terminal, because the terminal is the
/// fact that governs the frontier; everything else comes from the detail. The
/// crossing is named singularly — `capture` or `publish` — so the answer reads
/// like every other boundary answer rather than like a category.
fn recorded_boundary_failure(
    continuation: String,
    detail: &BoundaryFailure,
    terminal: &TerminalDisposition,
    state: &str,
) -> WhyBoundary {
    let ambiguous = terminal.disposition() == giwri_grammar::Disposition::PublishAmbiguous;
    WhyBoundary {
        activation: detail.activation().to_string(),
        kind: detail.crossing().keyword().to_owned(),
        record: detail.id().to_string(),
        state: state.to_owned(),
        outcome: terminal.disposition().key().to_owned(),
        terminal_observed_at_utc_ms: terminal.observed_at().map(ObservationTimestamp::utc_ms),
        terminal_clock_quality: terminal
            .observed_at()
            .map(|time| clock_quality_keyword(time.clock()).to_owned()),
        location: detail.location().to_owned(),
        // A crossing that did not resolve produced no immutable value, and a
        // value member that named one would be the answer inventing a fact.
        value: "none".to_owned(),
        transition: PublishTransition {
            created: detail
                .established()
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            ..PublishTransition::default()
        },
        ambiguous,
        guidance: ambiguous.then(|| AMBIGUITY_GUIDANCE.to_owned()),
        authority: why_authority(continuation, detail.authority()),
        statement: format!(
            "the boundary {} of {} did not complete: {}",
            detail.crossing(),
            detail.location(),
            detail.refusal()
        ),
    }
}

/// Renders one boundary crossing for a person.
#[must_use]
pub fn render_boundary(answer: &WhyBoundary) -> String {
    if answer.kind == "boundary" {
        let mut lines = vec![
            format!("activation {}: {}", answer.activation, answer.statement),
            format!(
                "  boundary {} recorded as {}, frontier state '{}'",
                answer.outcome, answer.record, answer.state
            ),
            "  no Waking: the engine performed this crossing itself".to_owned(),
        ];
        append_observation_time(
            &mut lines,
            "  ",
            "terminal disposition",
            answer.terminal_observed_at_utc_ms,
            answer.terminal_clock_quality.as_deref(),
        );
        return lines.join("\n");
    }
    let mut lines = vec![
        format!("activation {}: {}", answer.activation, answer.statement),
        format!(
            "  {} {} recorded as {}, frontier state '{}'",
            answer.kind, answer.outcome, answer.record, answer.state
        ),
        format!("  at {}", answer.location),
        "  no Waking: the engine performed this crossing itself".to_owned(),
    ];
    append_observation_time(
        &mut lines,
        "  ",
        "terminal disposition",
        answer.terminal_observed_at_utc_ms,
        answer.terminal_clock_quality.as_deref(),
    );
    append_observation_time(
        &mut lines,
        "  ",
        "boundary record authority",
        answer.authority.observed_at_utc_ms,
        answer.authority.clock_quality.as_deref(),
    );
    // Every fact the record carries about the transition, in the vocabulary the
    // publication itself used. A destructive crossing is exactly the one an
    // operator asks about, and an answer naming only what was created would
    // leave out the whole of what they came to find out.
    for (what, paths) in [
        ("created", &answer.transition.created),
        ("replaced", &answer.transition.replaced),
        ("removed", &answer.transition.removed),
        ("left as residue", &answer.transition.residue),
        ("could not settle", &answer.transition.conflicts),
        (
            "displaced and still standing aside",
            &answer.transition.displaced,
        ),
        (
            "could not be established beyond the first disagreement",
            &answer.transition.unresolved,
        ),
    ] {
        if paths.is_empty() {
            continue;
        }
        lines.push(format!("  {what} {} path(s):", paths.len()));
        for path in paths {
            lines.push(format!("    {path}"));
        }
    }
    if let Some(tree) = &answer.transition.preserved_pre_state {
        lines.push(format!(
            "  the prior destination state is preserved as {tree}"
        ));
    }
    if let Some(tree) = &answer.transition.merged_result {
        lines.push(format!("  the three-way resolution produced {tree}"));
    }
    lines.push(format!(
        "  caused by the boundary Activation of continuation {}, under a {} principal ({}, {})",
        answer.authority.continuation,
        answer.authority.principal,
        answer.authority.selection_source,
        answer.authority.assurance
    ));
    match &answer.authority.executor {
        Some(executor) => lines.push(format!("  performed by executor {executor}")),
        None => lines.push("  no executor was recorded for it".to_owned()),
    }
    if let Some(guidance) = &answer.guidance {
        lines.push(format!("  ambiguous: {guidance}"));
    }
    lines.join("\n")
}

/// Answers `why input-conflict <activation-id>`: the whole deterministic
/// witness §4.2 preserves for exactly this question.
///
/// # Errors
///
/// Returns [`GiwriError`] when the identity is unreadable, names no recorded
/// Activation, names a recorded fact of another family, or names an
/// Activation no contradiction terminalized.
pub fn explain_input_conflict(
    recorded: &Recorded,
    value: &str,
) -> Result<WhyInputConflict, GiwriError> {
    let id = resolve_activation(recorded, RecordedQuestion::InputConflict.location(), value)?;
    let conflict = recorded
        .conflicts
        .iter()
        .find(|conflict| conflict.activation() == id)
        .ok_or_else(|| {
            GiwriError::from(ExecError::new(
                RecordedQuestion::InputConflict.location(),
                ExecErrorKind::ActivationNotConflicted {
                    activation: id.to_string(),
                    state: recorded.frontier.of(id).keyword(),
                },
            ))
        })?;
    Ok(WhyInputConflict {
        activation: id.to_string(),
        record: conflict.id().to_string(),
        observed_at_utc_ms: conflict.observed_at().map(ObservationTimestamp::utc_ms),
        clock_quality: conflict
            .observed_at()
            .map(|time| clock_quality_keyword(time.clock()).to_owned()),
        overlaps: conflict
            .witness()
            .overlaps()
            .iter()
            .map(|witnessed| {
                let overlap = witnessed.overlap();
                WhyOverlap {
                    first: input_of(witnessed.first()),
                    second: input_of(witnessed.second()),
                    relation: relation_keyword(overlap.relation()).to_owned(),
                    node: overlap.node().as_node().to_owned(),
                    disagreement: overlap.disagreement().keyword().to_owned(),
                    held: overlap.held().map(value_of),
                    asserted: value_of(overlap.asserted()),
                    statement: overlap.to_string(),
                }
            })
            .collect(),
    })
}

/// One stream's line in the effective envelope: what the payload itself could
/// observe of that stream, and the ceiling it was enforced under.
fn render_stream_envelope(
    label: &str,
    envelope: &WhyStreamEnvelope,
    limit_bytes: Option<u64>,
) -> String {
    match limit_bytes {
        Some(limit) => format!(
            "    {label}: {} under a {limit}-byte ceiling",
            envelope.mode
        ),
        None => format!(
            "    {label}: {}, claimed by no declared slot",
            envelope.mode
        ),
    }
}

/// What became of one stream, in the engine's own words, followed by the
/// identity of whatever it kept, so a reader can go and read the bytes rather
/// than only be told they exist.
fn render_stream(indent: &str, label: &str, stream: &WhyStream) -> Vec<String> {
    let mut lines = vec![format!("{indent}{label}: {}", stream.statement)];
    if let Some(head) = &stream.head {
        lines.push(format!("{indent}  head {head}"));
    }
    if let Some(tail) = &stream.tail {
        lines.push(format!("{indent}  tail {tail}"));
    }
    lines
}

/// Adds a timestamp line only when both chronology and clock quality exist.
fn append_observation_time(
    lines: &mut Vec<String>,
    indent: &str,
    subject: &str,
    observed_at_utc_ms: Option<i64>,
    clock_quality: Option<&str>,
) {
    if let (Some(utc_ms), Some(quality)) = (observed_at_utc_ms, clock_quality) {
        lines.push(format!(
            "{indent}{subject} observed at {utc_ms} ms UTC ({quality}; advisory, not causal order)"
        ));
    }
}

/// Renders the human-readable answer to `why waking`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn render_waking(answer: &WhyWaking) -> String {
    let mut lines = vec![format!(
        "waking {} attempted activation {} for summon '{}'",
        answer.waking, answer.activation, answer.summon
    )];
    lines.push(match &answer.previous_waking {
        Some(previous) => format!(
            "  attempt {}, following waking {previous}",
            answer.attempt_ordinal
        ),
        None => format!(
            "  attempt {}, the first attempt at this Activation",
            answer.attempt_ordinal
        ),
    });
    lines.push(format!(
        "  authorized as {} by executor {} in continuation {}",
        answer.record, answer.executor, answer.continuation
    ));
    append_observation_time(
        &mut lines,
        "  ",
        "Waking authorization",
        answer.authorized_at_utc_ms,
        answer.authorization_clock_quality.as_deref(),
    );
    lines.push(format!(
        "  payload identity: uid {} gid {} ({})",
        answer.effective_uid, answer.effective_gid, answer.envelope.sandbox
    ));
    match &answer.inputs {
        Some(inputs) if inputs.is_empty() => lines.push(format!(
            "  inputs: resolved input set {} routes no value",
            answer.resolved_input_set
        )),
        Some(inputs) => {
            lines.push(format!(
                "  inputs: resolved input set {}",
                answer.resolved_input_set
            ));
            for input in inputs {
                lines.push(format!("    {}", input.statement));
            }
        }
        None => lines.push(format!(
            "  inputs: resolved input set {} names no admitted record",
            answer.resolved_input_set
        )),
    }
    append_observation_time(
        &mut lines,
        "  ",
        "resolved input set",
        answer.resolved_input_set_observed_at_utc_ms,
        answer.resolved_input_set_clock_quality.as_deref(),
    );
    let ceilings = &answer.envelope.ceilings;
    lines.push(format!(
        "  envelope: sandbox {}, network {}, ceiling {}ms, ambiguous_retry {}",
        answer.envelope.sandbox,
        answer.envelope.network,
        ceilings.wall_clock_ms,
        answer.envelope.ambiguous_retry
    ));
    for scope in &answer.envelope.scopes {
        lines.push(format!("    scope {} {}", scope.kind, scope.path));
    }
    lines.push(render_stream_envelope(
        "stdout",
        &answer.envelope.stdout,
        ceilings.stdout_bytes,
    ));
    lines.push(render_stream_envelope(
        "stderr",
        &answer.envelope.stderr,
        ceilings.stderr_bytes,
    ));
    lines.push(format!(
        "    core-file: {} bytes, {}",
        ceilings.core_file_bytes, ceilings.core_file_status
    ));
    lines.push(format!(
        "    writable scratch: {} bytes over {} entries, {}",
        ceilings.scratch_bytes, ceilings.scratch_entries, ceilings.scratch_status
    ));
    lines.push(format!(
        "  runtime: result {} is {}",
        answer.runtime.runtime_resolution_result, answer.runtime.status
    ));
    append_observation_time(
        &mut lines,
        "    ",
        "RuntimeResolution authorization",
        answer.runtime.resolution_authorized_at_utc_ms,
        answer.runtime.resolution_clock_quality.as_deref(),
    );
    append_observation_time(
        &mut lines,
        "    ",
        "RuntimeResolutionResult",
        answer.runtime.result_observed_at_utc_ms,
        answer.runtime.result_clock_quality.as_deref(),
    );
    if let Some(name) = &answer.runtime.runtime_name {
        lines.push(format!(
            "    Runtime '{name}' (definition {})",
            answer.runtime.runtime_definition.as_deref().unwrap_or("?")
        ));
    }
    if let Some(provider) = &answer.runtime.provider {
        lines.push(format!("    provider: {provider}"));
    }
    if let Some(class) = &answer.runtime.realization_class {
        let identity = answer.runtime.identity.as_ref();
        lines.push(
            match identity.and_then(|identity| identity.identity.as_deref()) {
                Some(text) => format!("    realization: class {class}, identity {text}"),
                None => format!(
                    "    realization: class {class}, identity {} (no comparable identity)",
                    identity.map_or("weak", |identity| identity.strength.as_str())
                ),
            },
        );
        lines.extend(render_facts("    ", "platform", &answer.runtime.platform));
        lines.extend(render_facts(
            "    ",
            "provenance",
            &answer.runtime.provenance,
        ));
    }
    if let Some(code) = &answer.runtime.failure_code {
        lines.push(format!(
            "    RuntimeResolution failed ({code}): provider setup produced no Waking's \
             realization"
        ));
        lines.extend(render_facts(
            "    ",
            "provenance",
            &answer.runtime.provenance,
        ));
    }
    if let Some(warning) = &answer.weak_warning {
        lines.push(format!("  warning: {warning}"));
    }
    if let Some(result) = &answer.result {
        lines.push(match &result.detail_code {
            Some(code) => format!(
                "  result {}: {} ({code}) after {}ms",
                result.record, result.disposition, result.elapsed_ms
            ),
            None => format!(
                "  result {}: {} after {}ms",
                result.record, result.disposition, result.elapsed_ms
            ),
        });
        append_observation_time(
            &mut lines,
            "    ",
            "WakingResult",
            result.observed_at_utc_ms,
            result.clock_quality.as_deref(),
        );
        if result.never_launched {
            lines.push(
                "    the payload never launched: this Waking was authorized and its outcome is \
                 known, but no process was spawned"
                    .to_owned(),
            );
        }
        for candidate in &result.candidates {
            lines.push(format!("    {}", candidate.statement));
        }
        lines.extend(render_stream("    ", "stdout", &result.stdout));
        lines.extend(render_stream("    ", "stderr", &result.stderr));
        if !result.secrets.is_empty() {
            lines.push("    secrets:".to_owned());
            for secret in &result.secrets {
                lines.push(format!("      {}", secret.statement));
            }
        }
        lines.push(format!("    cleanup: {}", result.cleanup.statement));
    }
    if let Some(ambiguity) = &answer.ambiguity {
        lines.push(
            "  no WakingResult is recorded: this attempt is potentially executed, and nothing \
             here may decide otherwise"
                .to_owned(),
        );
        lines.push(format!("    {}", ambiguity.statement));
        if let Some(fragment) = &ambiguity.fragment {
            lines.push(format!(
                "    fragment {}: what its streams had said, which decides nothing above",
                fragment.record
            ));
            append_observation_time(
                &mut lines,
                "      ",
                "stdio fragment",
                fragment.observed_at_utc_ms,
                fragment.clock_quality.as_deref(),
            );
            lines.extend(render_stream("      ", "stdout", &fragment.stdout));
            lines.extend(render_stream("      ", "stderr", &fragment.stderr));
        }
        if let Some(absence) = &ambiguity.no_fragment {
            lines.push(format!("    {absence}"));
        }
    }
    lines.join("\n")
}

/// Renders the human-readable answer to `why activation`.
#[must_use]
pub fn render_activation(answer: &WhyActivation) -> String {
    let mut lines = vec![format!(
        "activation {}: {}",
        answer.activation, answer.statement
    )];
    lines.push(format!(
        "  frontier state '{}': {}, and {}",
        answer.state,
        if answer.terminal {
            "terminal"
        } else {
            "not terminal"
        },
        if answer.authorizes_attempt {
            "another attempt is authorized"
        } else {
            "no further attempt is authorized"
        }
    ));
    if let (Some(utc_ms), Some(quality)) =
        (answer.observed_at_utc_ms, answer.clock_quality.as_deref())
    {
        lines.push(format!(
            "  Activation observed at {utc_ms} ms UTC ({quality}; advisory, not causal order)"
        ));
    }
    append_observation_time(
        &mut lines,
        "  ",
        "terminal disposition",
        answer.terminal_observed_at_utc_ms,
        answer.terminal_clock_quality.as_deref(),
    );
    render_activation_attempts(&mut lines, &answer.attempts);
    if let Some(resolution) = &answer.resolution {
        lines.push(match resolution.basis_kind.as_str() {
            "substitution" => format!(
                "  resolved by exact substitution from {}, recorded as {}",
                resolution.basis, resolution.record
            ),
            _ => format!(
                "  resolved by waking {}, recorded as {}",
                resolution.basis, resolution.record
            ),
        });
        append_observation_time(
            &mut lines,
            "  ",
            "Activation resolution",
            resolution.observed_at_utc_ms,
            resolution.clock_quality.as_deref(),
        );
    }
    if let Some(reuse) = &answer.reuse {
        lines.push(format!(
            "  exact reuse: {}, recorded as {}",
            reuse.statement, reuse.record
        ));
        append_observation_time(
            &mut lines,
            "  ",
            "reuse decision",
            reuse.observed_at_utc_ms,
            reuse.clock_quality.as_deref(),
        );
    }
    if let Some(conflict) = &answer.conflict {
        lines.push(format!(
            "  input conflict {} witnesses {} contradicting pair(s) at: {}",
            conflict.record,
            conflict.nodes.len(),
            conflict.nodes.join(", ")
        ));
        append_observation_time(
            &mut lines,
            "  ",
            "input conflict",
            conflict.observed_at_utc_ms,
            conflict.clock_quality.as_deref(),
        );
    }
    if let Some(provenance) = &answer.provenance {
        render_activation_provenance(provenance, &mut lines);
    }
    lines.join("\n")
}

fn render_activation_attempts(lines: &mut Vec<String>, attempts: &[WhyAttempt]) {
    if attempts.is_empty() {
        lines.push("  no Waking was ever authorized for it".to_owned());
        return;
    }
    lines.push("  attempts:".to_owned());
    for attempt in attempts {
        lines.push(match &attempt.disposition {
            Some(disposition) => format!(
                "    {}: waking {} ended '{disposition}'",
                attempt.ordinal, attempt.waking
            ),
            None => format!(
                "    {}: waking {} recorded no result and may have executed",
                attempt.ordinal, attempt.waking
            ),
        });
        append_observation_time(
            lines,
            "      ",
            "Waking authorization",
            attempt.authorized_at_utc_ms,
            attempt.authorization_clock_quality.as_deref(),
        );
        append_observation_time(
            lines,
            "      ",
            "WakingResult",
            attempt.result_observed_at_utc_ms,
            attempt.result_clock_quality.as_deref(),
        );
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one activation explanation keeps entry, edge, route, and recurrence provenance together"
)]
fn render_activation_provenance(provenance: &WhyActivationProvenance, lines: &mut Vec<String>) {
    lines.push(format!(
        "  belongs to GraphInstance {} through continuation {}",
        provenance.graph_instance, provenance.continuation
    ));
    if provenance.origin == "entry" {
        lines.push(format!(
            "  entry '{}' was {} ({})",
            provenance.summon,
            if provenance.selected == Some(true) {
                "selected"
            } else {
                "not selected"
            },
            provenance
                .selection
                .as_deref()
                .unwrap_or("unknown selection rule")
        ));
    } else if let Some(admission) = &provenance.admission {
        admission::render(admission, lines);
    } else {
        lines.push("  incoming AND-join edges:".to_owned());
        for edge in &provenance.incoming_edges {
            let source = edge.source_activation.as_deref().map_or_else(
                || "no predecessor Activation".to_owned(),
                |id| format!("Activation {id}"),
            );
            lines.push(format!(
                "    {} ({}) via {source}: {}",
                edge.producer,
                edge.producer_kind,
                if edge.activated {
                    "satisfied the join"
                } else {
                    "did not satisfy the join"
                }
            ));
        }
    }
    if let Some(visit) = &provenance.loop_visit {
        lines.push(format!(
            "  bounded cycle '{}' visit {} of {} (LoopVisit {})",
            visit.cycle_entry, visit.ordinal, visit.budget, visit.record
        ));
        if let (Some(previous), Some(decision)) = (
            visit.previous_visit.as_deref(),
            visit.back_edge_decision.as_deref(),
        ) {
            lines.push(format!(
                "    follows visit {previous}, admitted by back-edge RouteDecision {decision}"
            ));
        }
        for carry in &visit.carries {
            lines.push(format!(
                "    carry '{}' = {} from {} source {:?}",
                carry.name, carry.value, carry.stage, carry.origin
            ));
        }
    }
    for obligation in &provenance.obligations {
        lines.push(format!(
            "  EdgeObligation {} admits {} -> {}{}",
            obligation.record,
            obligation.source.as_deref().unwrap_or("entry"),
            obligation.target,
            obligation
                .visit
                .as_deref()
                .map_or_else(String::new, |visit| { format!(" in visit {visit}") })
        ));
        for binding in &obligation.bindings {
            lines.push(format!(
                "    binds {} from {}",
                binding.destination, binding.source
            ));
        }
        if let Some(decision) = &obligation.route_decision {
            lines.push(format!(
                "    RouteDecision {} at '{}' matched {}{}",
                decision.record,
                decision.route_site,
                decision.matching,
                decision
                    .disposition
                    .as_deref()
                    .map_or_else(String::new, |value| format!(" ({value})"))
            ));
            for rule in &decision.matched_rules {
                lines.push(format!("      matched rule {rule}"));
            }
            for fact in &decision.evaluated_facts {
                lines.push(format!(
                    "      evaluated {} from {}{}{}",
                    fact.kind,
                    fact.source,
                    fact.member
                        .as_deref()
                        .map_or_else(String::new, |member| format!(" member {member}")),
                    fact.selector
                        .as_deref()
                        .map_or_else(String::new, |selector| format!(" selector {selector}"))
                ));
            }
            lines.push(format!(
                "      requested [{}], admitted [{}]",
                decision.requested_targets.join(", "),
                decision.admitted_targets.join(", ")
            ));
        }
    }
    if let Some(decision) = &provenance.join_decision {
        lines.push(format!("  admitted by AND-join decision {decision}"));
    }
    for exhaustion in &provenance.exhaustions {
        lines.push(format!(
            "  bounded-cycle exhaustion: RouteDecision {} at '{}' requested back edge to '{}' on visit {} of {}; no next Activation or Waking was admitted (TerminalOccurrence {})",
            exhaustion.route_decision,
            exhaustion.route_site,
            exhaustion.requested_target,
            exhaustion.visit,
            exhaustion.max_visits,
            exhaustion.terminal_occurrence
        ));
    }
}

/// Renders a `GraphInstance` and its immutable Activation origins.
#[must_use]
pub fn render_graph_instance(answer: &WhyGraphInstance) -> String {
    let mut lines = render_graph_instance_overview(answer);
    if !answer.continuations.is_empty() {
        lines.push("  continuation tree:".to_owned());
        for continuation in &answer.continuations {
            match &continuation.parent {
                Some(parent) => lines.push(format!(
                    "    {} is a child of {}",
                    continuation.continuation, parent
                )),
                None => lines.push(format!("    {} is the root", continuation.continuation)),
            }
            if let (Some(utc_ms), Some(quality)) = (
                continuation.observed_at_utc_ms,
                continuation.clock_quality.as_deref(),
            ) {
                lines.push(format!(
                    "      observed at {utc_ms} ms UTC ({quality}; advisory, not causal order)"
                ));
            }
            if let Some(max_in_flight) = continuation.max_in_flight {
                lines.push(format!(
                    "      worker cap: {max_in_flight} Awakening(s) in flight"
                ));
            }
            if let Some(frontier) = &continuation.frontier {
                lines.push(format!(
                    "      parent cut: {} direct record(s) [{}]",
                    frontier.len(),
                    frontier.join(", ")
                ));
            }
        }
    }
    if !answer.branches.is_empty() {
        for branch in &answer.branches {
            lines.push(format!(
                "  branch leaf {} through [{}]:",
                branch.leaf,
                branch.lineage.join(" -> ")
            ));
            for segment in &branch.segments {
                lines.push(format!(
                    "    continuation {}: {} direct record(s), {} Activation(s), {} Waking(s)",
                    segment.continuation,
                    segment.records.len(),
                    segment.activations.len(),
                    segment.wakings.len()
                ));
                if !segment.activations.is_empty() {
                    lines.push(format!(
                        "      Activations: {}",
                        segment.activations.join(", ")
                    ));
                }
                if !segment.wakings.is_empty() {
                    lines.push(format!("      Wakings: {}", segment.wakings.join(", ")));
                }
            }
            if branch.activations.is_empty() {
                lines.push("    no Activation visits were recorded on this branch".to_owned());
            } else {
                for activation in &branch.activations {
                    render_graph_instance_activation(&mut lines, activation, "    ");
                }
            }
        }
    } else if answer.activations.is_empty() {
        lines.push("  no Activation visits were recorded".to_owned());
    } else {
        lines.push("  Activations:".to_owned());
        for activation in &answer.activations {
            render_graph_instance_activation(&mut lines, activation, "    ");
        }
    }
    lines.join("\n")
}

fn render_graph_instance_overview(answer: &WhyGraphInstance) -> Vec<String> {
    let mut lines = vec![format!(
        "graph instance {} started at {} ms UTC ({}; advisory, not causal order)",
        answer.graph_instance, answer.started_at_utc_ms, answer.clock_quality
    )];
    lines.push(format!("  root continuation: {}", answer.continuation));
    render_admission_capture(answer, &mut lines);
    lines.push(format!(
        "  source snapshot {} from {} path '{}'",
        answer.definition_text.identity, answer.source.kind, answer.source.path
    ));
    if let Some(matches) = answer.source.matches_loaded_text {
        lines.push(format!(
            "  admission Capture source bytes {} the loaded snapshot",
            if matches { "match" } else { "do not match" }
        ));
    }
    lines.push(format!(
        "  Ritual {}, graph {}, effective configuration {}",
        answer
            .normalized_ritual
            .as_deref()
            .unwrap_or(CONSUMER_SURFACE),
        answer
            .elaborated_graph
            .as_deref()
            .unwrap_or(CONSUMER_SURFACE),
        answer.effective_configuration.identity
    ));
    for argument in &answer.invocation_arguments {
        lines.push(format!(
            "  invocation argument {} ({}) = {}",
            argument.name, argument.origin, argument.json
        ));
    }
    lines.push(format!(
        "  executor profile {}, GIWRI {}",
        answer.executor_profile, answer.giwri_version
    ));
    if let Some(revision) = &answer.ritual_revision {
        lines.push(format!("  semantic history association: {revision}"));
    }
    lines
}

fn render_admission_capture(answer: &WhyGraphInstance, lines: &mut Vec<String>) {
    lines.push(format!(
        "  project {} through admission Capture {} (tree {})",
        answer.project, answer.admission_capture, answer.admission_tree
    ));
    append_observation_time(
        lines,
        "  ",
        "admission Capture",
        answer.admission_capture_observed_at_utc_ms,
        answer.admission_capture_clock_quality.as_deref(),
    );
}

fn render_graph_instance_activation(
    lines: &mut Vec<String>,
    activation: &WhyGraphInstanceActivation,
    indent: &str,
) {
    lines.push(format!(
        "{indent}{} '{}' is '{}' (created by {})",
        activation.activation, activation.summon, activation.state, activation.continuation
    ));
    if let (Some(utc_ms), Some(quality)) = (
        activation.observed_at_utc_ms,
        activation.clock_quality.as_deref(),
    ) {
        lines.push(format!(
            "{indent}  observed at {utc_ms} ms UTC ({quality}; advisory, not causal order)"
        ));
    }
    match activation.provenance.origin.as_str() {
        "entry" => lines.push(format!(
            "{indent}  entry root: {} ({})",
            if activation.provenance.selected == Some(true) {
                "selected"
            } else {
                "not selected"
            },
            activation
                .provenance
                .selection
                .as_deref()
                .unwrap_or("unknown selection rule")
        )),
        _ => {
            for edge in &activation.provenance.incoming_edges {
                lines.push(format!(
                    "{indent}  <- {} ({}) {}",
                    edge.producer,
                    edge.producer_kind,
                    if edge.activated {
                        "satisfied the AND-join"
                    } else {
                        "did not satisfy the AND-join"
                    }
                ));
            }
        }
    }
}

/// Renders the human-readable answer to `why input-conflict`.
#[must_use]
pub fn render_input_conflict(answer: &WhyInputConflict) -> String {
    let mut lines = vec![format!(
        "activation {} was terminalized 'input_conflicted' by {}",
        answer.activation, answer.record
    )];
    append_observation_time(
        &mut lines,
        "  ",
        "input conflict",
        answer.observed_at_utc_ms,
        answer.clock_quality.as_deref(),
    );
    lines.push(format!(
        "  {} contradicting pair(s):",
        answer.overlaps.len()
    ));
    for overlap in &answer.overlaps {
        lines.push(format!("    {}", overlap.first.statement));
        lines.push(format!("    {}", overlap.second.statement));
        lines.push(format!(
            "      {} [{}]",
            overlap.statement, overlap.relation
        ));
    }
    lines.join("\n")
}

/// Runs one recorded-history `why` question against the project beneath
/// `project_root` and returns the rendered report.
///
/// # Errors
///
/// Returns [`GiwriError`] when the engine substrate cannot be opened, the
/// recorded history cannot be read back, or the identity the question names
/// is unreadable, unrecorded, or a fact of another family.
///
/// # The pathname form, and why it is a test seam
///
/// The command surface no longer calls this. A project is resolved *and held*
/// once, at dispatch, and the anchor is what every stage receives — so a second
/// entry point taking a pathname would be a second resolution of the name the
/// anchor exists to settle. What it is still good for is a test that starts
/// from a fixture directory rather than from a parsed command line: it opens
/// the anchor the same way dispatch does and delegates, so the behaviour under
/// test is the behaviour that ships.
#[cfg(test)]
pub fn run(
    json: bool,
    project_root: &std::path::Path,
    question: RecordedQuestion,
    id: &str,
) -> Result<String, GiwriError> {
    run_anchored(
        json,
        &crate::project_resolution::anchor_project(project_root)?,
        question,
        id,
    )
}

/// The same question, against a project the caller already holds.
///
/// A recorded-history read is not a write, which is exactly why it was easy to
/// leave resolving its own pathname — and exactly why it must not. The reads
/// open this project's object store and record registry by name, and a name
/// that has come to mean another initialized project answers the question with
/// *that* project's recorded paths, provenance and execution metadata. The
/// operator sees an answer located at the root they asked about. Holding the
/// root and reading beneath the held descriptor is what makes the answer be
/// about the project the question named.
///
/// # Errors
///
/// As [`run`].
pub(crate) fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    question: RecordedQuestion,
    id: &str,
) -> Result<String, GiwriError> {
    let recorded = Recorded::read(question.location(), anchored)?;
    // One envelope, six answers. Every arm renders successfully the same way —
    // the caller's `--json` choice, no warnings, one typed answer, one renderer
    // for the human line — and only the answer and the renderer differ. Stating
    // the envelope once per arm made that shared policy six things to keep in
    // step, and a seventh the moment a question is added; stating it once makes
    // each arm responsible for exactly what is its own.
    Ok(match question {
        RecordedQuestion::Waking => answered(json, explain_waking(&recorded, id)?, render_waking),
        RecordedQuestion::Activation => {
            answered(json, explain_activation(&recorded, id)?, render_activation)
        }
        RecordedQuestion::InputConflict => answered(
            json,
            explain_input_conflict(&recorded, id)?,
            render_input_conflict,
        ),
        RecordedQuestion::Boundary => {
            answered(json, explain_boundary(&recorded, id)?, render_boundary)
        }
        RecordedQuestion::RuntimeResolution => answered(
            json,
            explain_runtime_resolution(&recorded, id)?,
            render_runtime_resolution,
        ),
        RecordedQuestion::GraphInstance => answered(
            json,
            explain_graph_instance(&recorded, id)?,
            render_graph_instance,
        ),
    })
}

pub(crate) fn run_report_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    graph_instance: &str,
) -> Result<String, GiwriError> {
    let recorded = Recorded::read("report.graph-instance", anchored)?;
    let answer = explain_graph_instance_outcome(&recorded, graph_instance, anchored.path())?;
    Ok(answered(
        json,
        answer,
        crate::awaken_command::render_graph_instance_outcome,
    ))
}

/// One recorded answer in this surface's success envelope.
///
/// Generic over the answer rather than written out per question, because the
/// envelope is the same policy every time — the caller's `--json` choice, no
/// warnings, one typed answer, one renderer for the human line — and only the
/// answer and the renderer differ. Stated per arm it was six copies of that
/// policy to keep in step, and a seventh the moment a question is added.
fn answered<T: serde::Serialize>(
    json: bool,
    answer: T,
    render: impl FnOnce(&T) -> String,
) -> String {
    crate::execute::render_success(json, Vec::new(), answer, render)
}

/// Every fixture below is built by running the real executor over a real
/// project and then reopening what it left on disk, so the facts these
/// questions are answered from are the facts an ordinary invocation records —
/// never a body a test wrote.
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn one_fallback_route_rule_decodes_through_the_singleton_iterator() {
        let rule = giwri_grammar::RouteRule {
            when: giwri_grammar::RouteWhen::Otherwise,
            targets: std::collections::BTreeSet::from([
                giwri_grammar::Name::new("recover").unwrap()
            ]),
        };
        let identity = giwri_ritual::normalized_route_rule_identity(&rule).unwrap();
        let canonical =
            giwri_engine::CanonicalRouteRuleIdentity::from_rule_identity(&identity).unwrap();

        assert_eq!(
            decode_rule_identities(std::slice::from_ref(&canonical))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn route_rule_identities_decode_empty_and_multiple_iterators() {
        let identity = |target: &str| {
            let rule = giwri_grammar::RouteRule {
                targets: std::collections::BTreeSet::from([
                    giwri_grammar::Name::new(target).unwrap()
                ]),
                when: giwri_grammar::RouteWhen::Otherwise,
            };
            let normalized = giwri_ritual::normalized_route_rule_identity(&rule).unwrap();
            giwri_engine::CanonicalRouteRuleIdentity::from_rule_identity(&normalized).unwrap()
        };
        let success = identity("success");
        let failure = identity("failure");

        assert_eq!(decode_rule_identities(&[]).unwrap().len(), 0);
        let identities = [success, failure];
        let decoded = decode_rule_identities(&identities).unwrap();
        assert_eq!(decoded.len(), 2);
        assert!(decoded.iter().all(serde_json::Value::is_object));
    }

    #[test]
    fn route_decision_explanation_retains_its_optional_waking_result() {
        let (root, ritual) = project(CROSSINGS);
        fs::create_dir(root.path().join("incoming")).unwrap();
        fs::write(root.path().join("incoming/note.txt"), b"note\n").unwrap();
        assert!(awaken(root.path(), &ritual, &[]));
        let recorded = reopen(root.path());
        let source = recorded
            .activations
            .iter()
            .find(|activation| activation.summon().as_str() == "observe")
            .expect("the Capture Summon was activated");
        let capture = recorded
            .captures
            .iter()
            .find(|capture| {
                matches!(
                    capture.authority().invocation(),
                    InvocationCause::Boundary { activation, .. }
                        if *activation == source.activation_id()
                )
            })
            .expect("the Capture observation belongs to the source Activation")
            .clone();
        let fate = giwri_engine::ActivationFate::Capture {
            activation: source.activation_id(),
            record: Box::new(capture),
        };
        let waking_result = RecordId::generate(RecordKind::WakingResult);
        let decision = RouteDecisionRecord::new(
            RecordId::generate(RecordKind::RouteDecision),
            source,
            &fate,
            None,
            None,
            Some(waking_result),
            vec![EvaluatedRouteFact::Attempt { waking_result }],
            RouteDecisionMatch::NoMatch,
            Vec::new(),
            Vec::new(),
        )
        .unwrap();

        let explanation = why_route_decision(&decision).unwrap();
        assert_eq!(explanation.waking_result, Some(waking_result.to_string()));
        assert_eq!(explanation.evaluated_facts[0].kind, "attempt");
    }

    #[test]
    fn fallback_route_decision_explains_its_canonical_fallback_rule() {
        let (_root, recorded) = recorded_with_invocation_argument();
        let source = recorded.activations.first().unwrap();
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            source.activation_id(),
            giwri_grammar::Disposition::Resolved,
        );
        let fate = giwri_engine::ActivationFate::Terminal(terminal);
        let fallback = giwri_grammar::RouteRule {
            when: giwri_grammar::RouteWhen::Otherwise,
            targets: std::collections::BTreeSet::from([
                giwri_grammar::Name::new("recover").unwrap()
            ]),
        };
        let normalized = giwri_ritual::normalized_route_rule_identity(&fallback).unwrap();
        let identity =
            giwri_engine::CanonicalRouteRuleIdentity::from_rule_identity(&normalized).unwrap();
        let target = giwri_grammar::Name::new("recover").unwrap();
        let decision = RouteDecisionRecord::new(
            RecordId::generate(RecordKind::RouteDecision),
            source,
            &fate,
            None,
            None,
            None,
            Vec::new(),
            RouteDecisionMatch::Fallback(identity),
            vec![target.clone()],
            vec![target],
        )
        .unwrap();

        let explanation = why_route_decision(&decision).unwrap();

        assert_eq!(explanation.matching, "fallback");
        assert_eq!(explanation.matched_rules.len(), 1);
        assert_eq!(explanation.requested_targets, vec!["recover"]);
    }

    #[test]
    fn evaluated_terminal_detail_retains_its_typed_member() {
        let fact = EvaluatedRouteFact::TerminalDetail {
            source: RecordId::generate(RecordKind::WakingResult),
            member: Some(giwri_engine::RouteDetailEvidenceMember::Slot),
        };

        let explanation = why_evaluated_route_fact(&fact);

        assert_eq!(explanation.kind, "terminal_detail");
        assert_eq!(explanation.member.as_deref(), Some("Slot"));
        assert_eq!(explanation.selector, None);
    }

    #[test]
    fn evaluated_route_value_facts_render_each_typed_source_selector() {
        let invocation = EvaluatedRouteFact::Value(RouteValueSelector::Invocation {
            invocation_values: RecordId::generate(RecordKind::InvocationValues),
            argument: giwri_grammar::Name::new("tier").unwrap(),
            fields: vec![giwri_grammar::Name::new("model").unwrap()],
        });
        let visit = EvaluatedRouteFact::Value(RouteValueSelector::Visit {
            visit: RecordId::generate(RecordKind::LoopVisit),
            value: giwri_engine::VisitValueSelector::Carry(
                giwri_grammar::Name::new("plan").unwrap(),
            ),
            fields: vec![giwri_grammar::Name::new("review").unwrap()],
        });
        let resolution = EvaluatedRouteFact::Value(RouteValueSelector::Resolution {
            resolution: RecordId::generate(RecordKind::ActivationResolution),
            slot: giwri_grammar::Name::new("result").unwrap(),
            fields: vec![giwri_grammar::Name::new("status").unwrap()],
        });

        let invocation = why_evaluated_route_fact(&invocation);
        let visit = why_evaluated_route_fact(&visit);
        let resolution = why_evaluated_route_fact(&resolution);

        assert_eq!(invocation.kind, "invocation_value");
        assert!(
            invocation
                .selector
                .as_deref()
                .unwrap()
                .ends_with("tier.model")
        );
        assert_eq!(visit.kind, "visit_value");
        let visit_selector = visit.selector.as_deref().unwrap();
        assert!(visit_selector.contains("Carry"));
        assert!(visit_selector.ends_with(".review"));
        assert_eq!(resolution.kind, "resolution_value");
        assert!(
            resolution
                .selector
                .as_deref()
                .unwrap()
                .ends_with("result.status")
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one recorded invocation tests all typed binding sources and destination renderings against the same obligation"
    )]
    fn activation_obligation_renders_each_typed_binding_destination_and_source() {
        let (_root, mut recorded) = recorded_with_invocation_argument();
        let continuation = recorded
            .continuations
            .iter()
            .find(|continuation| continuation.parent().is_none())
            .unwrap();
        let invocation_values = recorded.invocation_values[0].id();
        let graph_instance = recorded
            .graph_instances
            .iter()
            .find(|instance| instance.id() == continuation.graph_instance())
            .unwrap();
        let visit = LoopVisitRecord::first(
            RecordId::generate(RecordKind::LoopVisit),
            graph_instance,
            continuation,
            giwri_grammar::Name::new("review").unwrap(),
            2,
            Vec::new(),
        )
        .unwrap();
        let mut bindings = vec![
            giwri_engine::EdgeBindingReference::new(
                EdgeBindingDestination::View {
                    target: giwri_grammar::ViewPath::new("/in/argument").unwrap(),
                    access: giwri_grammar::AccessMode::Read,
                },
                EdgeBindingSourceReference::InvocationArgument {
                    invocation_values,
                    argument: giwri_grammar::Name::new("region").unwrap(),
                },
            )
            .unwrap(),
            giwri_engine::EdgeBindingReference::new(
                EdgeBindingDestination::Environment(
                    giwri_grammar::EnvironmentVariableName::new("MODEL_TIER").unwrap(),
                ),
                EdgeBindingSourceReference::VisitValue {
                    visit: visit.id(),
                    value: giwri_engine::VisitValueReference::Number,
                },
            )
            .unwrap(),
            giwri_engine::EdgeBindingReference::new(
                EdgeBindingDestination::View {
                    target: giwri_grammar::ViewPath::new("/in/resolution").unwrap(),
                    access: giwri_grammar::AccessMode::Read,
                },
                EdgeBindingSourceReference::ActivationResolution {
                    resolution: RecordId::generate(RecordKind::ActivationResolution),
                    slot: giwri_grammar::Name::new("result").unwrap(),
                },
            )
            .unwrap(),
            giwri_engine::EdgeBindingReference::new(
                EdgeBindingDestination::View {
                    target: giwri_grammar::ViewPath::new("/in/capture").unwrap(),
                    access: giwri_grammar::AccessMode::Read,
                },
                EdgeBindingSourceReference::Capture {
                    capture: RecordId::generate(RecordKind::Capture),
                },
            )
            .unwrap(),
            giwri_engine::EdgeBindingReference::new(
                EdgeBindingDestination::Stdin,
                EdgeBindingSourceReference::Evidence {
                    waking_result: RecordId::generate(RecordKind::WakingResult),
                    slot: giwri_grammar::Name::new("diagnostic").unwrap(),
                },
            )
            .unwrap(),
        ];
        bindings.sort_by_key(|binding| match binding.destination() {
            EdgeBindingDestination::View { target, .. } => format!("view:{}", target.as_node()),
            EdgeBindingDestination::Environment(name) => format!("env:{name}"),
            EdgeBindingDestination::Stdin => "stdin".to_owned(),
        });
        let obligation = EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            continuation,
            EdgeObligationOrigin::InitialEntry { invocation_values },
            None,
            giwri_grammar::Name::new("review").unwrap(),
            Some(visit.id()),
            None,
            bindings,
        )
        .unwrap();
        let id = obligation.id();
        recorded.edge_obligations.push(obligation);

        let explanation = why_activation_obligation(&recorded, id).unwrap();

        assert_eq!(explanation.route_decision, None);
        assert_eq!(explanation.bindings.len(), 5);
        assert!(explanation.bindings.iter().any(|binding| {
            binding.destination.starts_with("read ")
                && binding.source.starts_with("invocation argument region")
        }));
        assert!(
            explanation
                .bindings
                .iter()
                .any(|binding| binding.destination == "environment MODEL_TIER")
        );
        assert!(
            explanation
                .bindings
                .iter()
                .any(|binding| binding.destination == "stdin")
        );
        assert!(
            explanation
                .bindings
                .iter()
                .any(|binding| binding.source.starts_with("visit "))
        );
        assert!(
            explanation
                .bindings
                .iter()
                .any(|binding| binding.source.starts_with("resolution "))
        );
        assert!(
            explanation
                .bindings
                .iter()
                .any(|binding| binding.source.starts_with("Capture "))
        );
        assert!(
            explanation
                .bindings
                .iter()
                .any(|binding| binding.source.contains("evidence slot diagnostic"))
        );
    }

    #[test]
    fn activation_provenance_renders_optional_route_fact_member() {
        let provenance = WhyActivationProvenance {
            graph_instance: "graph".to_owned(),
            continuation: "continuation".to_owned(),
            summon: "summon".to_owned(),
            origin: "incoming_edges".to_owned(),
            selected: None,
            selection: None,
            incoming_edges: Vec::new(),
            obligations: vec![WhyActivationObligation {
                record: "obligation".to_owned(),
                source: Some("source".to_owned()),
                target: "target".to_owned(),
                visit: None,
                cohort: None,
                bindings: Vec::new(),
                route_decision: Some(WhyRouteDecision {
                    record: "decision".to_owned(),
                    route_site: "route".to_owned(),
                    terminal_fate: "terminal".to_owned(),
                    matching: "all_match".to_owned(),
                    disposition: None,
                    matched_rules: Vec::new(),
                    evaluated_facts: vec![WhyEvaluatedRouteFact {
                        kind: "terminal_detail".to_owned(),
                        source: "fate".to_owned(),
                        member: Some("Signal".to_owned()),
                        selector: None,
                    }],
                    requested_targets: Vec::new(),
                    admitted_targets: Vec::new(),
                    waking_result: None,
                }),
            }],
            join_decision: None,
            loop_visit: None,
            exhaustions: Vec::new(),
            admission: None,
        };
        let mut lines = Vec::new();

        render_activation_provenance(&provenance, &mut lines);

        assert!(lines.iter().any(|line| line.contains("member Signal")));
    }

    #[test]
    fn recorded_storage_failures_keep_the_project_location() {
        let error = map_record_storage::<()>(
            Err(giwri_store::StoreError::new(
                "registry",
                giwri_store::StoreErrorKind::UnreadableRecordRegistry(
                    "injected read refusal".to_owned(),
                ),
            )),
            "/fixture/project",
        )
        .expect_err("a storage refusal is mapped to the project boundary");

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
        assert!(error.to_string().contains("/fixture/project"));
        assert!(error.to_string().contains("injected read refusal"));

        let registry_error = map_record_storage::<Vec<RegisteredRecord>>(
            Err(giwri_store::StoreError::new(
                "registry",
                giwri_store::StoreErrorKind::UnreadableRecordRegistry(
                    "injected family enumeration refusal".to_owned(),
                ),
            )),
            "/fixture/project",
        )
        .expect_err("a registry enumeration refusal is also located at the project boundary");
        assert_eq!(
            crate::error_code::code(&registry_error),
            "unwritable_engine_substrate"
        );
        assert!(registry_error.to_string().contains("/fixture/project"));
        assert!(
            registry_error
                .to_string()
                .contains("injected family enumeration refusal")
        );
    }

    /// The fixture project root, opened and held, for the tests that call the
    /// anchored reads directly.
    fn held(root: &Path) -> ProjectAnchor {
        ProjectAnchor::open(root).expect("a fixture project root opens")
    }
    use giwri_domain::{
        ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp, RecordId,
    };
    use giwri_engine::{
        ActivationPlan, AttemptCoordinates, DEFAULT_CEILING, EffectiveResourceCeilings,
        EnvelopeSummary, ReuseOutcome, ViewSpec, WakingAdmissions, record_waking,
    };
    use giwri_sandbox::{NetworkAuthority, SandboxKind};
    use giwri_store::RecordTransaction;
    use std::fs;
    use tempfile::TempDir;

    const LINEAR: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"echo hi > dist/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "policy.resolved = [\"report\"]\n\n",
        "[ritual.summon.report]\n",
        "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt\"]\n",
        "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    );

    /// A Capture crossing followed by a Publish of the same subtree, so one
    /// project records both directions of the boundary.
    const CROSSINGS: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"observe\"]\n\n",
        "[ritual.summon.observe]\n",
        "capture = { source = \"incoming/\" }\n",
        "slots.snapshot = { kind = \"tree\" }\n\n",
        "[ritual.summon.release]\n",
        "publish = { from = \"observe.snapshot\", destination = \"released/\" }\n",
        "after = [\"observe\"]\n",
    );

    /// One Summon whose declared contract is only half satisfied: the attempt
    /// writes one declared slot and not the other.
    const PARTIAL_CONTRACT: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"partial\"]\n\n",
        "[ritual.summon.partial]\ncommand = [\"sh\", \"-c\", \"echo hi > out/present.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.present = { path = \"/out/present.txt\", kind = \"file\" }\n",
        "slots.absent = { path = \"/out/absent.txt\", kind = \"file\" }\n",
    );

    /// A payload that outlives its authored ceiling.
    const TIMES_OUT: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"slow\"]\n\n",
        "[ritual.summon.slow]\ncommand = [\"sleep\", \"30\"]\n",
        "timeout = \"1s\"\n",
    );

    /// Two independent contradictions at once: two file values asserted at one
    /// node, and a file asserted inside a tree that holds nothing there.
    const CONTRADICTS: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\", \"c\", \"d\"]\n\n",
        "[ritual.summon.a]\ncommand = [\"sh\", \"-c\", \"echo a > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.b]\ncommand = [\"sh\", \"-c\", \"echo b > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.c]\n",
        "command = [\"sh\", \"-c\", \"mkdir -p tree/held && echo x > tree/held/f.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/tree/\" }]\n",
        "slots.forest = { path = \"/tree/\", kind = \"tree\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.d]\ncommand = [\"sh\", \"-c\", \"echo d > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"true\"]\n",
        "input = [\n",
        "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "  { from = \"c.forest\", target = \"/t/\", access = \"read\" },\n",
        "  { from = \"d.result\", target = \"/t/missing.txt\", access = \"read\" },\n",
        "]\n",
    );

    /// One Summon whose author refuses automatic replay of an unknown outcome.
    const UNSAFE_REPLAY: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"effectful\"]\n\n",
        "[ritual.summon.effectful]\ncommand = [\"true\"]\n",
        "ambiguous_retry = \"unsafe\"\n",
    );

    /// The exact installable a Nix-sourced Runtime here authors.
    ///
    /// Its spelling is the point: a Nix installable is retained provenance,
    /// not a reference GIWRI normalizes, so what an operator reads back must
    /// be character for character what the author wrote.
    const INSTALLABLE: &str = "github:NixOS/nixpkgs/24.05#hello";

    /// A Ritual whose Runtime is Nix-sourced, so the pinned definition an
    /// authoritative resolution names really does carry a Nix installable
    /// rather than a provider name attached to a sourceless Runtime.
    ///
    /// Nothing awakens it: this module measures what inspection *says* about
    /// recorded provider operations, and realizing this installable would
    /// measure Nix. The realizations are stated as the durable facts the real
    /// adapter states, and read back through the one decode path.
    const NIX_SOURCED: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nname = \"ci\"\ndefault-runtime = \"env\"\nentries = [\"build\"]\n\n",
        "[ritual.runtime.env]\n",
        "source = { nix = \"github:NixOS/nixpkgs/24.05#hello\" }\n",
        "capabilities = []\n\n",
        "[ritual.summon.build]\ncommand = [\"hello\"]\n",
    );

    /// A project root with a `giwri.toml` and one Ritual document, set up the
    /// way an author's would be.
    fn project(text: &str) -> (TempDir, std::path::PathBuf) {
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join("giwri.toml"),
            "giwri_schema = \"0.5.1\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"incoming\", \"out\", \"r.toml\", \"released\"]\n",
        )
        .unwrap();
        let path = directory.path().join("r.toml");
        fs::write(&path, text).unwrap();
        (directory, path)
    }

    /// Runs the real executor, unsandboxed and headless, over `entries`, and
    /// reports whether every attempted Activation resolved.
    fn awaken(root: &Path, ritual: &Path, entries: &[&str]) -> bool {
        let selected: Vec<String> = entries.iter().map(|entry| (*entry).to_owned()).collect();
        let (payload, sound) =
            crate::awaken_command::run(root, ritual, &selected, true, &[], None, &mut Vec::new())
                .expect("the executor composes over a valid document");
        assert!(!payload.visits.is_empty(), "the run visited something");
        sound
    }

    #[test]
    fn an_admitted_activation_reports_its_admission_origin() {
        let (_root, recorded) = recorded_with_invocation_argument();
        let continuation = recorded.activations[0].continuation();
        let admitted = ActivationRecord::admitted(
            RecordId::generate(RecordKind::Activation),
            continuation,
            giwri_grammar::Name::new("build").unwrap(),
            RecordId::generate(RecordKind::AdmissionDecision),
            None,
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Unknown),
        )
        .unwrap();
        let provenance = activation_provenance(&recorded, &admitted).unwrap();
        assert_eq!(provenance.origin, "admission");
        assert_eq!(provenance.incoming_edges.len(), 0);
    }

    fn recorded_with_invocation_argument() -> (TempDir, Recorded) {
        const WITH_ARGUMENT: &str = concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"argument\"\nentries = [\"build\"]\n\n",
            "[ritual.argument.region]\nkind = \"json\"\n",
            "shape = { type = \"string\", max_bytes = 64 }\ndefault = \"north\"\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
        );
        let (root, ritual) = project(WITH_ARGUMENT);
        let anchor = held(root.path());
        let arguments = std::collections::BTreeMap::from([(
            giwri_grammar::Name::new("region").unwrap(),
            CanonicalJson::string("west"),
        )]);
        let (payload, sound) = crate::awaken_command::run_anchored_with_arguments(
            &anchor,
            &ritual,
            &[],
            &arguments,
            true,
            &[],
            None,
            &mut Vec::new(),
        )
        .unwrap();
        assert!(sound, "{payload:?}");
        let recorded = reopen(root.path());
        (root, recorded)
    }

    fn invocation_record_with_value_digest(
        record: &InvocationValuesRecord,
        digest: giwri_domain::ContentDigest,
    ) -> InvocationValuesRecord {
        let original = record.arguments()[0].value().to_string();
        let bytes = String::from_utf8(record.to_canonical_bytes()).unwrap();
        assert_eq!(bytes.matches(&original).count(), 1);
        InvocationValuesRecord::decode(bytes.replace(&original, &digest.to_string()).as_bytes())
            .unwrap()
    }

    /// Reopens the project and reads back everything it recorded.
    fn reopen(root: &Path) -> Recorded {
        Recorded::read("test", &held(root)).expect("a project this test itself wrote is readable")
    }

    fn assert_timestamp(observed_at_utc_ms: Option<i64>, clock_quality: Option<&str>) {
        assert!(observed_at_utc_ms.is_some());
        assert_eq!(clock_quality, Some("unknown"));
    }

    fn assert_timestamp_json(value: &serde_json::Value, utc_ms_key: &str, quality_key: &str) {
        assert!(value[utc_ms_key].is_number());
        assert_eq!(value[quality_key], "unknown");
    }

    fn assert_timestamp_absent_json(
        value: &serde_json::Value,
        utc_ms_key: &str,
        quality_key: &str,
    ) {
        assert!(value.get(utc_ms_key).is_none());
        assert!(value.get(quality_key).is_none());
    }

    fn assert_timestamp_rendering(rendered: &str, subjects: &[&str]) {
        for subject in subjects {
            assert!(
                rendered.contains(&format!("{subject} observed at ")),
                "{subject} timestamp missing:\n{rendered}"
            );
        }
        assert!(
            rendered.contains("advisory, not causal order"),
            "{rendered}"
        );
    }

    fn assert_waking_observation_times(machine: &serde_json::Value, rendered: &str) {
        assert!(machine["authorized_at_utc_ms"].is_number());
        assert_eq!(machine["authorization_clock_quality"], "unknown");
        assert!(machine["result"]["observed_at_utc_ms"].is_number());
        assert_eq!(machine["result"]["clock_quality"], "unknown");
        assert!(machine["runtime"]["resolution_authorized_at_utc_ms"].is_number());
        assert_eq!(machine["runtime"]["resolution_clock_quality"], "unknown");
        assert!(machine["runtime"]["result_observed_at_utc_ms"].is_number());
        assert_eq!(machine["runtime"]["result_clock_quality"], "unknown");
        assert_timestamp_rendering(
            rendered,
            &[
                "Waking authorization",
                "WakingResult",
                "RuntimeResolution authorization",
                "RuntimeResolutionResult",
            ],
        );

        let mut legacy_machine = machine.clone();
        legacy_machine
            .as_object_mut()
            .unwrap()
            .remove("authorized_at_utc_ms");
        legacy_machine
            .as_object_mut()
            .unwrap()
            .remove("authorization_clock_quality");
        for field in [
            "resolution_authorized_at_utc_ms",
            "resolution_clock_quality",
            "result_observed_at_utc_ms",
            "result_clock_quality",
        ] {
            legacy_machine["runtime"]
                .as_object_mut()
                .unwrap()
                .remove(field);
        }
        for field in ["observed_at_utc_ms", "clock_quality"] {
            legacy_machine["result"]
                .as_object_mut()
                .unwrap()
                .remove(field);
        }
        let legacy: WhyWaking = serde_json::from_value(legacy_machine)
            .expect("older why output decodes without invented timestamps");
        assert_eq!(legacy.authorized_at_utc_ms, None);
        assert_eq!(legacy.result.unwrap().observed_at_utc_ms, None);
    }

    fn assert_runtime_resolution_observation_times(answer: &WhyRuntimeResolution, rendered: &str) {
        let machine = serde_json::to_value(answer).unwrap();
        assert_timestamp_json(
            &machine,
            "authorized_at_utc_ms",
            "authorization_clock_quality",
        );
        assert!(rendered.contains("RuntimeResolution authorization observed at "));
        if answer.result.is_some() {
            assert!(machine["result_observed_at_utc_ms"].is_number());
            assert_eq!(machine["result_clock_quality"], "unknown");
            assert!(rendered.contains("RuntimeResolutionResult observed at "));
        } else {
            assert_timestamp_absent_json(
                &machine,
                "result_observed_at_utc_ms",
                "result_clock_quality",
            );
            assert!(!rendered.contains("RuntimeResolutionResult observed at "));
        }
        assert!(
            rendered.contains("advisory, not causal order"),
            "{rendered}"
        );
    }

    fn assert_admission_capture_time(machine: &serde_json::Value, rendered: &str) {
        assert_timestamp_json(
            &machine["payload"],
            "admission_capture_observed_at_utc_ms",
            "admission_capture_clock_quality",
        );
        assert_timestamp_rendering(rendered, &["admission Capture"]);
    }

    fn activation_for(recorded: &Recorded, summon: &str) -> ActivationId {
        recorded
            .activations
            .iter()
            .find(|activation| activation.summon().as_str() == summon)
            .expect("the fixture records each named Activation")
            .activation_id()
    }

    fn activation_with_origin(
        activation: &ActivationRecord,
        origin: &giwri_domain::CanonicalJson,
    ) -> ActivationRecord {
        let original =
            giwri_domain::CanonicalJson::parse(&activation.to_canonical_bytes()).unwrap();
        let members = original
            .members()
            .unwrap()
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    if name == "origin" {
                        origin.clone()
                    } else {
                        value.clone()
                    },
                )
            })
            .collect();
        let changed =
            giwri_domain::CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        ActivationRecord::decode(&changed).unwrap()
    }

    fn rebuild_graph_instance(
        old: &GraphInstanceRecord,
        definition_text: giwri_domain::ContentDigest,
        effective_configuration: giwri_domain::ContentDigest,
        admission_tree: giwri_domain::ContentDigest,
        ritual_revision: Option<RecordId>,
    ) -> GraphInstanceRecord {
        GraphInstanceRecord::new(
            old.id(),
            definition_text,
            old.normalized_ritual().expect("a producer-routed instance"),
            old.normalized_fault_overlay(),
            old.normalized_run_metadata(),
            old.elaborated_graph().expect("a producer-routed instance"),
            effective_configuration,
            old.admission_capture(),
            admission_tree,
            old.source().clone(),
            old.started_at(),
            old.executor_profile(),
            old.giwri_version(),
            ritual_revision,
        )
        .unwrap()
    }

    /// The Activation the reconstructed frontier puts on the row `keyword`
    /// names.
    fn activation_on(recorded: &Recorded, keyword: &str) -> ActivationId {
        let wanted = format!("a recorded Activation on the '{keyword}' row");
        recorded
            .frontier
            .activations()
            .iter()
            .find(|frontier| frontier.state().keyword() == keyword)
            .expect(&wanted)
            .activation()
    }

    /// The attempt at the Activation of `summon`.
    fn waking_of(recorded: &Recorded, summon: &str) -> WakingId {
        let wanted = format!("a recorded Waking of '{summon}'");
        recorded
            .wakings
            .iter()
            .find(|waking| waking.summon().as_str() == summon)
            .expect(&wanted)
            .waking()
    }

    /// Records one further Waking of `activation` and nothing else — no
    /// result, no fate — through the ordinary [`record_waking`] boundary over
    /// the project's own store.
    ///
    /// That is exactly the one recorded state `ambiguous_retry` governs, and
    /// the only way to reach it is to leave the terminal group unwritten,
    /// which is what an interruption does.
    fn record_further_waking(
        root: &Path,
        ritual: &Path,
        summon: &str,
        activation: ActivationId,
        coordinates: AttemptCoordinates,
    ) -> WakingId {
        let loaded = crate::document_loading::load(ritual).unwrap();
        let name = giwri_grammar::Name::new(summon).unwrap();
        let declared = loaded.graph.ritual().summons.get(&name).unwrap();
        let runtime = loaded.graph.runtime(&name).unwrap();
        let plan = ActivationPlan::of_summon(
            activation,
            ExecutionContinuationId::generate(),
            name.clone(),
            declared,
            runtime,
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new(Vec::new()),
        )
        .at(coordinates);

        let objects = LocalObjectStore::create(root).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
        let attempt = WakingId::generate();
        let waking = Waking::new(
            RecordId::generate(RecordKind::Waking),
            attempt,
            &plan,
            ReuseOutcome::Miss,
            None,
            &giwri_engine::ObtainedRuntimeReference::new(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                &giwri_engine::EffectiveEnvironment::default(),
            ),
            EnvelopeSummary::new(
                Vec::new(),
                NetworkAuthority::Denied,
                EffectiveResourceCeilings::sandboxed(DEFAULT_CEILING),
            ),
            SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(0, ClockQuality::Unknown),
        );
        record_waking(
            content.as_ref(),
            &registry,
            &WakingAdmissions::new(),
            &waking,
            None,
        )
        .expect("the Waking becomes durable");
        attempt
    }

    /// As [`record_further_waking`], naming a specific, already-recorded
    /// `RuntimeResolutionResult` identity rather than an unlinked one.
    #[allow(clippy::too_many_arguments)]
    fn record_further_waking_with_result(
        root: &Path,
        ritual: &Path,
        summon: &str,
        activation: ActivationId,
        coordinates: AttemptCoordinates,
        runtime_resolution_result: RecordId,
    ) -> WakingId {
        let loaded = crate::document_loading::load(ritual).unwrap();
        let name = giwri_grammar::Name::new(summon).unwrap();
        let declared = loaded.graph.ritual().summons.get(&name).unwrap();
        let runtime = loaded.graph.runtime(&name).unwrap();
        let plan = ActivationPlan::of_summon(
            activation,
            ExecutionContinuationId::generate(),
            name.clone(),
            declared,
            runtime,
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new(Vec::new()),
        )
        .at(coordinates);

        let objects = LocalObjectStore::create(root).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
        let attempt = WakingId::generate();
        let waking = Waking::new(
            RecordId::generate(RecordKind::Waking),
            attempt,
            &plan,
            ReuseOutcome::Miss,
            None,
            &giwri_engine::ObtainedRuntimeReference::new(
                runtime_resolution_result,
                &giwri_engine::EffectiveEnvironment::default(),
            ),
            EnvelopeSummary::new(
                Vec::new(),
                NetworkAuthority::Denied,
                EffectiveResourceCeilings::sandboxed(DEFAULT_CEILING),
            ),
            SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(0, ClockQuality::Unknown),
        );
        record_waking(
            content.as_ref(),
            &registry,
            &WakingAdmissions::new(),
            &waking,
            None,
        )
        .expect("the Waking becomes durable");
        attempt
    }

    /// The explicitly unsandboxed backend records what it did not establish,
    /// and `why waking` says so rather than leaving a reader to infer it from
    /// the sandbox kind.
    ///
    /// `docs/waking-resource-ceiling-semantics.md` §9: for an engine-policy
    /// dimension this is the third legitimate outcome beside enforce and
    /// refuse. Nothing is claimed, and the record says exactly what held.
    #[test]
    fn an_unsandboxed_waking_explains_which_ceilings_were_never_established() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let answer =
            explain_waking(&recorded, &waking_of(&recorded, "report").to_string()).unwrap();

        assert_eq!(answer.envelope.sandbox, "unsandboxed");
        let ceilings = &answer.envelope.ceilings;
        assert_eq!(ceilings.core_file_status, "not_established");
        assert_eq!(ceilings.scratch_status, "not_established");
        assert_eq!(
            ceilings.core_file_bytes, 0,
            "the resolved value is still finite and still recorded: what the status says is \
             that this backend did not apply it"
        );
        assert!(ceilings.scratch_bytes > 0);
        assert!(ceilings.scratch_entries > 0);
        assert!(
            ceilings.wall_clock_ms > 0,
            "and every authored ceiling is engine-enforced on this backend, so it carries no \
             status at all"
        );

        let rendered = render_waking(&answer);
        assert!(
            rendered.contains("core-file: 0 bytes, not_established"),
            "{rendered}"
        );
        assert!(
            rendered.contains(&format!(
                "writable scratch: {} bytes over {} entries, not_established",
                ceilings.scratch_bytes, ceilings.scratch_entries
            )),
            "the status is asserted on the scratch line itself: two fragments matched anywhere              would pass on the core-file line's own `not_established`: {rendered}"
        );
        assert!(
            rendered.contains("sandbox unsandboxed"),
            "the enforcement backend is rendered beside the ceilings it explains: {rendered}"
        );

        // Historical analysis compares values rather than scraping prose: the
        // machine answer carries every dimension as its own field, named as the
        // record names it.
        let machine = serde_json::to_value(&answer).expect("the answer serializes");
        let ceilings = &machine["envelope"]["ceilings"];
        for dimension in [
            "wall_clock_ms",
            "core_file_bytes",
            "core_file_status",
            "scratch_bytes",
            "scratch_entries",
            "scratch_status",
        ] {
            assert!(
                !ceilings[dimension].is_null(),
                "{dimension} is a field an analysis can compare: {ceilings}"
            );
        }
        assert!(
            ceilings["stdout_bytes"].is_null(),
            "and a stream no slot claimed states no ceiling rather than a zero: {ceilings}"
        );
    }

    #[test]
    fn a_resolved_waking_renders_its_summon_envelope_inputs_and_terminal_facts() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());

        let answer =
            explain_waking(&recorded, &waking_of(&recorded, "report").to_string()).unwrap();
        assert_eq!(answer.summon, "report");
        assert_eq!(answer.attempt_ordinal, 0);
        assert_eq!(answer.previous_waking, None);
        assert_eq!(answer.envelope.sandbox, "unsandboxed");
        assert_eq!(answer.envelope.network, "denied");
        assert_eq!(answer.envelope.ambiguous_retry, "safe");
        assert!(answer.resolved_input_set_observed_at_utc_ms.is_some());
        assert_eq!(
            answer.resolved_input_set_clock_quality.as_deref(),
            Some("unknown")
        );
        assert!(
            answer
                .envelope
                .scopes
                .iter()
                .any(|scope| scope.kind == "read" && scope.path == "/in"),
            "the inherited input scope is in the recorded envelope: {:?}",
            answer.envelope.scopes
        );

        let inputs = answer.inputs.as_ref().expect("an admitted resolved set");
        assert_eq!(inputs.len(), 1);
        let input = &inputs[0];
        assert_eq!(input.source, "resolution");
        assert_eq!(input.slot, "artifacts");
        assert_eq!(input.target, "/in");
        assert_eq!(input.access, "read");
        assert_eq!(input.value.kind, "directory");
        let canonical: giwri_domain::ContentDigest = input
            .value
            .content
            .parse()
            .expect("the machine payload keeps the canonical self-describing digest");
        assert_eq!(input.value.content, canonical.to_string());
        let provenance = &input.provenance;
        assert!(
            provenance.starts_with("activation_resolution:"),
            "a 'resolution' input is authoritative through an ActivationResolution: {provenance}"
        );

        let input_set_json = serde_json::to_value(&answer).unwrap();
        assert!(input_set_json["resolved_input_set_observed_at_utc_ms"].is_number());
        assert_eq!(
            input_set_json["resolved_input_set_clock_quality"],
            "unknown"
        );
        let input_set_rendered = render_waking(&answer);
        assert!(
            input_set_rendered.contains("resolved input set observed at "),
            "the fact's time is rendered beside the input set: {input_set_rendered}"
        );
        assert!(
            input_set_rendered.contains("advisory, not causal order"),
            "time does not imply causal order: {input_set_rendered}"
        );

        let result = answer.result.as_ref().expect("a reported attempt");
        assert_eq!(result.disposition, "resolved");
        assert_eq!(result.detail_code, None);
        assert_eq!(result.candidates.len(), 1);
        assert_eq!(result.candidates[0].slot, "report");
        assert_eq!(
            result.candidates[0].value.as_ref().map(|value| &value.kind),
            Some(&"file".to_owned())
        );
        let reported = result.candidates[0]
            .value
            .as_ref()
            .expect("a satisfied slot carries its value");
        let reported_digest: giwri_domain::ContentDigest = reported
            .content
            .parse()
            .expect("the machine payload keeps the canonical self-describing digest");
        let statement = &result.candidates[0].statement;
        let bare = giwri_domain::render_bare_hex(reported_digest.bytes());
        assert!(statement.contains(&bare), "{statement}");
        assert_eq!(result.cleanup.outcome, "removed");
        assert_eq!(result.cleanup.detail, None);
        assert!(answer.ambiguity.is_none());

        let rendered = render_waking(&answer);
        assert!(rendered.starts_with("waking "), "{rendered}");
        assert!(rendered.contains("for summon 'report'"), "{rendered}");
        assert!(rendered.contains("the first attempt"), "{rendered}");
        assert!(
            rendered.contains("  inputs: resolved input set "),
            "{rendered}"
        );
        assert!(rendered.contains("    scope read /in"), "{rendered}");
        assert!(rendered.contains("resolved after "), "{rendered}");
        assert!(rendered.contains("cleanup: removed"), "{rendered}");

        let json = serde_json::to_string(&answer).unwrap();
        let machine: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_waking_observation_times(&machine, &rendered);
        assert_eq!(serde_json::from_str::<WhyWaking>(&json).unwrap(), answer);
    }

    /// An entry Summon routes nothing, and its recorded set says exactly that
    /// rather than being absent.
    #[test]
    fn an_entry_waking_renders_a_recorded_set_that_routes_no_value() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());

        let answer = explain_waking(&recorded, &waking_of(&recorded, "build").to_string()).unwrap();
        assert_eq!(answer.inputs, Some(Vec::new()));
        let rendered = render_waking(&answer);
        assert!(rendered.contains("routes no value"), "{rendered}");
        assert!(
            rendered.contains(&format!(
                "payload identity: uid {} gid {} ({})",
                answer.effective_uid, answer.effective_gid, answer.envelope.sandbox
            )),
            "{rendered}"
        );
    }

    #[test]
    fn a_contract_failure_renders_every_declared_slot_satisfied_or_not() {
        let (root, ritual) = project(PARTIAL_CONTRACT);
        assert!(
            !awaken(root.path(), &ritual, &["partial"]),
            "a half-satisfied contract does not resolve"
        );
        let recorded = reopen(root.path());

        let answer =
            explain_waking(&recorded, &waking_of(&recorded, "partial").to_string()).unwrap();
        let result = answer.result.as_ref().expect("a reported attempt");
        assert_eq!(result.disposition, "contract_failed");
        assert_eq!(result.detail_code, Some("slot_missing".to_owned()));

        let absent = result
            .candidates
            .iter()
            .find(|candidate| candidate.slot == "absent")
            .expect("the unsatisfied slot is still reported");
        assert_eq!(absent.unsatisfied, Some("missing".to_owned()));
        assert!(absent.value.is_none());

        let present = result
            .candidates
            .iter()
            .find(|candidate| candidate.slot == "present")
            .expect("the satisfied slot is reported beside it");
        assert!(present.value.is_some());
        assert!(present.unsatisfied.is_none());

        let rendered = render_waking(&answer);
        assert!(
            rendered.contains("contract_failed (slot_missing)"),
            "{rendered}"
        );
        assert!(
            rendered.contains("slot 'absent' was not satisfied: missing"),
            "{rendered}"
        );
        assert!(rendered.contains("slot 'present' = file "), "{rendered}");
    }

    #[test]
    fn a_timeout_renders_its_registered_detail_code() {
        let (root, ritual) = project(TIMES_OUT);
        assert!(
            !awaken(root.path(), &ritual, &["slow"]),
            "an attempt that outlives its ceiling does not resolve"
        );
        let recorded = reopen(root.path());

        let answer = explain_waking(&recorded, &waking_of(&recorded, "slow").to_string()).unwrap();
        let result = answer.result.as_ref().expect("a reported attempt");
        assert_eq!(result.disposition, "execution_failed");
        assert_eq!(result.detail_code, Some("timeout".to_owned()));
        assert_eq!(answer.envelope.ceilings.wall_clock_ms, 1_000);
        let rendered = render_waking(&answer);
        assert!(rendered.contains("ceiling 1000ms"), "{rendered}");
    }

    /// A Waking's recorded `runtime_resolution_result` joins against the
    /// `RuntimeResolution`/`RuntimeResolutionResult` history, and the
    /// unsandboxed bootstrap realization renders the weak-enforcement
    /// warning.
    #[test]
    fn a_waking_renders_the_runtime_it_actually_used_and_the_weak_warning() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());

        let answer = explain_waking(&recorded, &waking_of(&recorded, "build").to_string()).unwrap();
        assert_eq!(answer.runtime.status, "resolved");
        assert_eq!(answer.runtime.runtime_name.as_deref(), Some("local"));
        assert!(answer.runtime.runtime_definition.is_some());
        assert_eq!(
            answer.runtime.realization_class.as_deref(),
            Some("bootstrap")
        );
        let identity = answer.runtime.identity.as_ref().expect("a stated identity");
        assert_eq!(identity.strength, "weak");
        assert_eq!(
            identity.identity, None,
            "a weak identity states no comparable value"
        );
        assert_eq!(
            answer
                .weak_warning
                .as_deref()
                .map(|warning| warning.contains("unsandboxed")),
            Some(true)
        );

        let rendered = render_waking(&answer);
        assert!(rendered.contains("runtime: result"), "{rendered}");
        assert!(rendered.contains("Runtime 'local'"), "{rendered}");
        assert!(
            rendered.contains("warning: this attempt ran under"),
            "{rendered}"
        );

        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(serde_json::from_str::<WhyWaking>(&json).unwrap(), answer);
    }

    /// The weak-enforcement warning is exhaustive over the two sandbox kinds
    /// this build has: present for the unsandboxed bootstrap realization
    /// (exercised end to end above), absent for kernel-enforced isolation.
    /// M2.1 has no sandboxed provider yet to exercise this end to end, so the
    /// pure classification is asserted directly.
    #[test]
    fn the_weak_warning_is_present_only_for_the_unsandboxed_realization() {
        assert!(weak_warning_of(SandboxKind::Unsandboxed).is_some());
        assert_eq!(weak_warning_of(SandboxKind::LinuxNamespaces), None);
    }

    /// A declared payload-secret requirement's recorded status is reported by
    /// name, delivery, and outcome — and no rendered or serialized form ever
    /// carries the value.
    #[test]
    fn a_waking_reports_its_secret_requirements_without_values() {
        let (root, ritual) = project(concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\ndefault-runtime = \"agent\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
            "[ritual.runtime.agent]\ncapabilities = []\n",
            "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
        ));
        let selected: Vec<String> = vec!["only".to_owned()];
        let (payload, sound) = crate::awaken_command::run(
            root.path(),
            &ritual,
            &selected,
            true,
            &["agent-api=CARGO_PKG_NAME".to_owned()],
            None,
            &mut Vec::new(),
        )
        .expect("the executor composes over a valid document");
        assert!(sound, "{payload:?}");

        let recorded = reopen(root.path());
        let answer = explain_waking(&recorded, &waking_of(&recorded, "only").to_string()).unwrap();
        let result = answer.result.as_ref().expect("a reported attempt");
        assert!(!result.never_launched);
        assert_eq!(result.secrets.len(), 1);
        let secret = &result.secrets[0];
        assert_eq!(secret.reference, "agent-api");
        assert_eq!(secret.delivery, "env");
        assert_eq!(secret.target, "AGENT_API_KEY");
        assert_eq!(secret.source, "invocation-environment");
        assert!(secret.resolved);

        let rendered = render_waking(&answer);
        assert!(rendered.contains("secrets:"), "{rendered}");
        assert!(rendered.contains("secret 'agent-api'"), "{rendered}");

        // `CARGO_PKG_NAME` is set by cargo for every test binary, so this is
        // a real read of the real invoking environment's actual value —
        // never present anywhere the JSON states, only the non-secret target
        // variable name it was delivered to.
        let secret_value = std::env::var("CARGO_PKG_NAME").expect("cargo sets this");
        let json = serde_json::to_string(&answer).unwrap();
        assert!(
            !json.contains(&secret_value),
            "the JSON names no secret value, only non-secret provenance: {json}"
        );
    }

    /// An unconfigured declared secret is a known never-launched Waking, and
    /// the rendering distinguishes it from an ordinary launched failure.
    #[test]
    fn an_unconfigured_secret_renders_as_never_launched() {
        let (root, ritual) = project(concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\ndefault-runtime = \"agent\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
            "[ritual.runtime.agent]\ncapabilities = []\n",
            "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
        ));
        assert!(
            !awaken(root.path(), &ritual, &["only"]),
            "an unconfigured declared secret never launches"
        );
        let recorded = reopen(root.path());
        let answer = explain_waking(&recorded, &waking_of(&recorded, "only").to_string()).unwrap();
        let result = answer
            .result
            .as_ref()
            .expect("a known non-launch is a reported attempt");
        assert_eq!(result.detail_code, Some("secret_unresolved".to_owned()));
        assert!(result.never_launched);
        assert!(!result.secrets[0].resolved);

        let rendered = render_waking(&answer);
        assert!(
            rendered.contains("the payload never launched"),
            "{rendered}"
        );
    }

    /// The three failure/ambiguity classes the R7 plan names render visibly
    /// distinct from one another: a `RuntimeResolution` failure with no
    /// Waking at all, a Waking known-never-launched, and a Waking with no
    /// `WakingResult`. The last two are covered by the tests beside this one;
    /// this covers the first, plus the fourth recorded state the same family
    /// admits — an ambiguous provider operation with no result either.
    #[test]
    fn a_runtime_resolution_failure_answers_distinctly_with_no_waking() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a real Waking exists beside the manually injected fixtures below"
        );
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new("build").unwrap();
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();

        let request = giwri_engine::ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        );
        let provider = giwri_grammar::Name::new("test-provider").unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);

        let admit_resolution = |resolution: &RuntimeResolution| {
            let preserved = content
                .preserve(RuntimeResolution::DOMAIN, &resolution.to_canonical_bytes())
                .unwrap();
            let mut transaction = registry.begin().unwrap();
            transaction.admit(resolution.id(), preserved).unwrap();
            transaction.finalize().unwrap();
        };
        let admit_result = |result: &RuntimeResolutionResult| {
            let preserved = content
                .preserve(
                    RuntimeResolutionResult::DOMAIN,
                    &result.to_canonical_bytes(),
                )
                .unwrap();
            let mut transaction = registry.begin().unwrap();
            transaction.admit(result.id(), preserved).unwrap();
            transaction.finalize().unwrap();
        };

        let failed_resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            provider.clone(),
            observed_at,
        );
        admit_resolution(&failed_resolution);
        let refusal = giwri_engine::ProviderRefusal::new(
            giwri_grammar::Name::new("unreachable").unwrap(),
            giwri_engine::ProviderFacts::none(),
        );
        let failed_result = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            failed_resolution.id(),
            refusal,
            observed_at,
        );
        admit_result(&failed_result);

        let ambiguous_resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            provider,
            observed_at,
        );
        admit_resolution(&ambiguous_resolution);
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());

        let failed = explain_runtime_resolution(&recorded, &failed_resolution.id().to_string())
            .expect("a failed resolution answers");
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.failure_code.as_deref(), Some("unreachable"));
        assert_eq!(
            failed.result.as_deref(),
            Some(failed_result.id().to_string().as_str())
        );
        let rendered = render_runtime_resolution(&failed);
        assert!(
            rendered.contains("failed") && rendered.contains("provider setup produced no Waking"),
            "{rendered}"
        );
        assert_runtime_resolution_observation_times(&failed, &rendered);

        // The same fact, asked by the result's own identity.
        let by_result = explain_runtime_resolution(&recorded, &failed_result.id().to_string())
            .expect("the result identity answers the same fact");
        assert_eq!(by_result, failed);

        let ambiguous =
            explain_runtime_resolution(&recorded, &ambiguous_resolution.id().to_string())
                .expect("an ambiguous provider operation still answers");
        assert_eq!(ambiguous.status, "ambiguous");
        assert!(ambiguous.result.is_none());
        let rendered = render_runtime_resolution(&ambiguous);
        assert!(
            rendered.contains("ambiguous provider operation")
                && rendered.contains("no workflow payload may have run"),
            "{rendered}"
        );
        assert_runtime_resolution_observation_times(&ambiguous, &rendered);
        assert_ne!(
            rendered,
            render_runtime_resolution(&failed),
            "a failed operation and an ambiguous one must never render the same"
        );
    }

    /// A fixture-only realization stating a strong, provider-native identity
    /// — the shape a hermetic M2.2/M2.3 provider will eventually report, and
    /// the only way to construct [`giwri_engine::RealizationFacts`] from outside
    /// `giwri-engine` without duplicating its own decode logic.
    struct StrongFixtureRealization {
        class: giwri_grammar::Name,
        identity: RealizationIdentity,
        userspace: Vec<giwri_engine::UserspaceProjection>,
        environment: Vec<giwri_engine::EnvironmentContribution>,
    }

    impl giwri_engine::RuntimeRealization for StrongFixtureRealization {
        fn class(&self) -> &giwri_grammar::Name {
            &self.class
        }

        fn identity(&self) -> &RealizationIdentity {
            &self.identity
        }

        fn userspace(&self) -> &[giwri_engine::UserspaceProjection] {
            &self.userspace
        }

        fn environment(&self) -> &[giwri_engine::EnvironmentContribution] {
            &self.environment
        }

        fn platform(&self) -> &ProviderFacts {
            static EMPTY: std::sync::OnceLock<ProviderFacts> = std::sync::OnceLock::new();
            EMPTY.get_or_init(ProviderFacts::none)
        }

        fn provenance(&self) -> &ProviderFacts {
            self.platform()
        }
    }

    /// A resolved `RuntimeResolutionResult` with a strong, comparable
    /// realization identity: distinct from the bootstrap Runtime's weak
    /// identity, and the only recorded state that exercises the `Resolved`
    /// rendering `why runtime-resolution` and `why waking` both carry.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn a_resolved_runtime_resolution_with_a_strong_identity_renders_it() {
        use giwri_engine::RuntimeRealization as _;

        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new("build").unwrap();
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);

        let request = giwri_engine::ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        );
        let resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            giwri_grammar::Name::new("hermetic-fixture").unwrap(),
            observed_at,
        );
        let preserved = content
            .preserve(RuntimeResolution::DOMAIN, &resolution.to_canonical_bytes())
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(resolution.id(), preserved).unwrap();
        transaction.finalize().unwrap();

        let realization = StrongFixtureRealization {
            class: giwri_grammar::Name::new("oci").unwrap(),
            identity: RealizationIdentity::Strong(
                giwri_engine::ProviderText::new("sha256:deadbeef").unwrap(),
            ),
            userspace: Vec::new(),
            environment: Vec::new(),
        };
        // `RealizationFacts::of` only ever reads `class`/`identity`/
        // `platform`/`provenance`, but the trait this fixture implements
        // still declares `userspace`/`environment`, and this call is the only
        // proof they were wired up correctly rather than left as an
        // unreachable stub of the trait.
        assert_eq!(realization.userspace(), []);
        assert_eq!(realization.environment(), []);
        let facts = giwri_engine::RealizationFacts::of(&realization);
        let result = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution.id(),
            facts,
            observed_at,
        );
        let preserved = content
            .preserve(
                RuntimeResolutionResult::DOMAIN,
                &result.to_canonical_bytes(),
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(result.id(), preserved).unwrap();
        transaction.finalize().unwrap();
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());
        let answer = explain_runtime_resolution(&recorded, &resolution.id().to_string())
            .expect("a resolved operation answers");
        assert_eq!(answer.status, "resolved");
        assert_eq!(answer.realization_class.as_deref(), Some("oci"));
        let identity = answer.identity.as_ref().expect("a stated identity");
        assert_eq!(identity.strength, "strong");
        assert_eq!(identity.identity.as_deref(), Some("sha256:deadbeef"));
        let rendered = render_runtime_resolution(&answer);
        assert!(rendered.contains("realized Runtime"), "{rendered}");
        assert!(
            rendered.contains("identity: strong sha256:deadbeef"),
            "{rendered}"
        );

        // A Waking referencing this same strong-identity result renders that
        // identity in `why waking` too, not only in `why runtime-resolution`.
        let strong_waking_id = record_further_waking_with_result(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
            result.id(),
        );
        let recorded_with_strong = reopen(root.path());
        let strong_answer =
            explain_waking(&recorded_with_strong, &strong_waking_id.to_string()).unwrap();
        assert_eq!(strong_answer.runtime.status, "resolved");
        let rendered_waking = render_waking(&strong_answer);
        assert!(
            rendered_waking.contains("identity sha256:deadbeef"),
            "{rendered_waking}"
        );
    }

    /// Recorded history may also hold a Waking whose own
    /// `RuntimeResolutionResult` identity names a `Failed` outcome rather
    /// than the ordinary `Resolved`/absent-result states covered elsewhere:
    /// an unreachable state through ordinary execution (a Waking is never
    /// authorized without a successful result), but the rendering must still
    /// state it truthfully if recorded history ever holds it, rather than
    /// assuming the outcome it joins against.
    #[test]
    fn a_waking_joined_against_a_failed_runtime_resolution_result_still_renders_truthfully() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new("build").unwrap();
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);
        let request = giwri_engine::ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        );
        let resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            giwri_grammar::Name::new("hermetic-fixture").unwrap(),
            observed_at,
        );
        let refusal = giwri_engine::ProviderRefusal::new(
            giwri_grammar::Name::new("busy").unwrap(),
            ProviderFacts::none(),
        );
        let failed_result = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution.id(),
            refusal,
            observed_at,
        );
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let preserved = content
            .preserve(RuntimeResolution::DOMAIN, &resolution.to_canonical_bytes())
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(resolution.id(), preserved).unwrap();
        transaction.finalize().unwrap();
        let preserved = content
            .preserve(
                RuntimeResolutionResult::DOMAIN,
                &failed_result.to_canonical_bytes(),
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(failed_result.id(), preserved).unwrap();
        transaction.finalize().unwrap();
        drop(registry);
        drop(content);

        let waking_id = record_further_waking_with_result(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
            failed_result.id(),
        );
        let recorded = reopen(root.path());
        let answer = explain_waking(&recorded, &waking_id.to_string()).unwrap();
        assert_eq!(answer.runtime.status, "failed");
        assert_eq!(answer.runtime.failure_code.as_deref(), Some("busy"));
        let rendered = render_waking(&answer);
        assert!(
            rendered.contains("RuntimeResolution failed (busy)"),
            "{rendered}"
        );
    }

    /// Admits `bytes` under `domain` as `id`: the two-step preserve-then-admit
    /// every hand-built fixture record in this module performs.
    fn admit(
        content: &ContentStore<LocalObjectStore>,
        registry: &DurableRecordRegistry,
        domain: giwri_domain::DigestDomain,
        id: RecordId,
        bytes: &[u8],
    ) {
        let preserved = content.preserve(domain, bytes).unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(id, preserved).unwrap();
        transaction.finalize().unwrap();
    }

    /// A bounded, non-empty [`giwri_engine::ProviderText`] -- the only shape a
    /// durable record can carry, and the one every provider-stated value in
    /// this module's provider fixtures, OCI and Nix alike, is built from.
    fn provider_text(value: &str) -> giwri_engine::ProviderText {
        giwri_engine::ProviderText::new(value).unwrap()
    }

    fn provider_name(value: &str) -> giwri_grammar::Name {
        giwri_grammar::Name::new(value).unwrap()
    }

    /// A fixture realization stating exactly the class, identity, platform,
    /// and provenance field names one real provider adapter states. The OCI
    /// adapter (`crate::hermetic_provider::OciRealization::of`,
    /// `crate::hermetic_resolution::ResolvedUserspace`) states `oci-rootfs`,
    /// `os`/`architecture`, and `source`/`config-digest`/`layer-count`/
    /// `distribution-tool`/`application-tool`/`image-env-count`/
    /// `resolved-index-digest`; the Nix adapter
    /// (`crate::hermetic_provider::NixRealization::of`) states
    /// `nix-environment`, `system`, and `source`/`closure-count`/
    /// `realization-tool-version`/`realization-tool-origin`. Both adapters are
    /// private to `giwri-engine` (`runtime_realization`'s own architecture test
    /// confines "oci", "nix" and friends to a narrow, tested allowlist of
    /// adapter modules), so this is the only way this crate's inspection
    /// surface can be proven against either real vocabulary without importing
    /// a registry client or a Nix of its own. This one fixture serves both:
    /// the inspection surface is generic, so measuring it through two
    /// provider-shaped fixtures rather than two fixture types is the point.
    /// [`giwri_engine::RealizationFacts::of`] is the one route from a live
    /// realization to the durable facts a result records, and this fixture is
    /// read back through the identical decode path a real result of either
    /// provider would be -- nothing here reimplements that decode.
    struct ProviderShapedRealization {
        class: giwri_grammar::Name,
        identity: RealizationIdentity,
        platform: ProviderFacts,
        provenance: ProviderFacts,
    }

    impl giwri_engine::RuntimeRealization for ProviderShapedRealization {
        fn class(&self) -> &giwri_grammar::Name {
            &self.class
        }

        fn identity(&self) -> &RealizationIdentity {
            &self.identity
        }

        fn userspace(&self) -> &[giwri_engine::UserspaceProjection] {
            &[]
        }

        fn environment(&self) -> &[giwri_engine::EnvironmentContribution] {
            &[]
        }

        fn platform(&self) -> &ProviderFacts {
            &self.platform
        }

        fn provenance(&self) -> &ProviderFacts {
            &self.provenance
        }
    }

    /// The durable facts a real OCI resolution of `source` to `manifest`
    /// would record, honouring `index` when the reference went through one --
    /// the real field names, real values shaped as the adapter states them.
    fn oci_realization_facts(
        manifest: &str,
        source: &str,
        index: Option<&str>,
    ) -> giwri_engine::RealizationFacts {
        use giwri_engine::RuntimeRealization as _;

        let mut provenance = vec![
            (provider_name("source"), provider_text(source)),
            (
                provider_name("config-digest"),
                provider_text(
                    "sha256:cfg0000000000000000000000000000000000000000000000000000000000",
                ),
            ),
            (provider_name("layer-count"), provider_text("3")),
            (
                provider_name("distribution-tool"),
                provider_text("oci-client 0.17"),
            ),
            (
                provider_name("application-tool"),
                provider_text("ocirender 0.2.2"),
            ),
            (provider_name("image-env-count"), provider_text("2")),
        ];
        if let Some(index) = index {
            provenance.push((provider_name("resolved-index-digest"), provider_text(index)));
        }
        let realization = ProviderShapedRealization {
            class: provider_name("oci-rootfs"),
            identity: RealizationIdentity::Strong(provider_text(manifest)),
            platform: ProviderFacts::stating([
                (provider_name("os"), provider_text("linux")),
                (provider_name("architecture"), provider_text("amd64")),
            ]),
            provenance: ProviderFacts::stating(provenance),
        };
        // `RealizationFacts::of` only ever reads `class`/`identity`/
        // `platform`/`provenance`, but `RuntimeRealization` still declares
        // `userspace`/`environment`, and this is the only proof they were
        // wired up correctly rather than left as an unreachable stub of the
        // trait -- the same reasoning `StrongFixtureRealization`'s own test
        // states.
        assert_eq!(realization.userspace(), []);
        assert_eq!(realization.environment(), []);
        giwri_engine::RealizationFacts::of(&realization)
    }

    /// Builds and admits one authoritative `RuntimeResolution` naming
    /// `provider` over `runtime`, plus the resolved `RuntimeResolutionResult`
    /// recording `facts` against it.
    fn admit_resolved_runtime_resolution(
        content: &ContentStore<LocalObjectStore>,
        registry: &DurableRecordRegistry,
        runtime: giwri_ritual::EffectiveRuntime<'_>,
        provider: &str,
        facts: giwri_engine::RealizationFacts,
        observed_at: ObservationTimestamp,
    ) -> (RuntimeResolution, RuntimeResolutionResult) {
        let request = giwri_engine::ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        );
        let resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            giwri_grammar::Name::new(provider).unwrap(),
            observed_at,
        );
        admit(
            content,
            registry,
            RuntimeResolution::DOMAIN,
            resolution.id(),
            &resolution.to_canonical_bytes(),
        );

        let result = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution.id(),
            facts,
            observed_at,
        );
        admit(
            content,
            registry,
            RuntimeResolutionResult::DOMAIN,
            result.id(),
            &result.to_canonical_bytes(),
        );
        (resolution, result)
    }

    /// The durable facts a real Nix resolution of `installable` to `output`
    /// would record: the realized output store path as the strong identity
    /// (settled decision 4), Nix's own `system` statement as the platform
    /// (settled decision 3), and the provenance
    /// `crate::hermetic_provider::NixRealization::of` states -- the authored
    /// installable verbatim, the closure's *size* rather than its members,
    /// the tool's own version statement, and which search layer located it.
    ///
    /// `closure_count` is a count on purpose: where this executor holds the
    /// closure's members is not history, so no member path can reach a
    /// durable record and therefore none can reach an inspection answer.
    fn nix_realization_facts(
        output: &str,
        installable: &str,
        closure_count: usize,
    ) -> giwri_engine::RealizationFacts {
        // The trait's `userspace`/`environment` methods are exercised where
        // `ProviderShapedRealization`'s own assertions state it; this builder
        // differs only in the vocabulary it states.
        giwri_engine::RealizationFacts::of(&ProviderShapedRealization {
            class: provider_name("nix-environment"),
            identity: RealizationIdentity::Strong(provider_text(output)),
            platform: ProviderFacts::stating([(
                provider_name("system"),
                provider_text("x86_64-linux"),
            )]),
            provenance: ProviderFacts::stating([
                (provider_name("source"), provider_text(installable)),
                (
                    provider_name("closure-count"),
                    provider_text(&closure_count.to_string()),
                ),
                (
                    provider_name("realization-tool-version"),
                    provider_text("nix (Nix) 2.35.2"),
                ),
                (
                    provider_name("realization-tool-origin"),
                    provider_text("daemon-profile"),
                ),
            ]),
        })
    }

    /// Admits one failed `RuntimeResolution` per `(code, provenance)` over the
    /// Ritual `text` authors, and asserts each renders a useful explanation of
    /// why no Waking exists: the refusal code, the statement that no workflow
    /// payload may have run, and every fact the provider stated to explain it.
    ///
    /// Shared by both providers' refusal suites because the surface under
    /// measurement is one generic renderer: a second copy of this loop would
    /// be measuring a second thing that does not exist.
    fn refusals_render_useful_explanations(
        text: &str,
        summon: &str,
        provider: &str,
        codes: &[(&str, &[(&str, &str)])],
    ) {
        let (root, ritual) = project(text);
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new(summon).unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();

        let mut resolutions = Vec::new();
        for (code, facts) in codes {
            let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
            let request = giwri_engine::ResolutionRequest::new(
                runtime,
                ExecutionContinuationId::generate(),
                ExecutorInstanceId::generate(),
            );
            let resolution = RuntimeResolution::new(
                RecordId::generate(RecordKind::RuntimeResolution),
                &request,
                provider_name(provider),
                observed_at,
            );
            admit(
                &content,
                &registry,
                RuntimeResolution::DOMAIN,
                resolution.id(),
                &resolution.to_canonical_bytes(),
            );

            let refusal = giwri_engine::ProviderRefusal::new(
                provider_name(code),
                ProviderFacts::stating(
                    facts
                        .iter()
                        .map(|(fact, value)| (provider_name(fact), provider_text(value))),
                ),
            );
            let result = RuntimeResolutionResult::failed(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                resolution.id(),
                refusal,
                observed_at,
            );
            admit(
                &content,
                &registry,
                RuntimeResolutionResult::DOMAIN,
                result.id(),
                &result.to_canonical_bytes(),
            );
            resolutions.push((*code, *facts, resolution.id()));
        }
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());
        for (code, facts, resolution_id) in resolutions {
            let answer = explain_runtime_resolution(&recorded, &resolution_id.to_string()).unwrap();
            assert_eq!(answer.status, "failed");
            assert_eq!(answer.failure_code.as_deref(), Some(code));
            assert_eq!(
                answer.provenance.get("provider").map(String::as_str),
                Some(provider)
            );

            let rendered = render_runtime_resolution(&answer);
            assert!(rendered.contains(code), "{rendered}");
            assert!(
                rendered.contains("no workflow payload may have run"),
                "{rendered}"
            );
            assert!(rendered.contains("  provenance:"), "{rendered}");
            for (fact, value) in facts {
                assert!(
                    rendered.contains(&format!("    {fact}: {value}")),
                    "{rendered}"
                );
            }
        }
    }

    /// O7: a real OCI realization's provenance renders under the real
    /// adapter's own stable field names, reused rather than re-decoded, and
    /// carries no credential text -- matching `crate::hermetic_provider`'s
    /// structural guarantee that a registry credential never reaches
    /// `RealizationFacts` (module doc: "Credentials are unreachable from
    /// anything durable"), checked here at the one seam an operator actually
    /// reads.
    #[test]
    fn oci_realization_provenance_renders_with_the_real_field_names_and_no_credential_text() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new("build").unwrap();
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();

        let manifest = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let index = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let source = "registry.example.test/base:v1";
        let facts = oci_realization_facts(manifest, source, Some(index));
        let (resolution, result) = admit_resolved_runtime_resolution(
            &content,
            &registry,
            runtime,
            "oci",
            facts,
            observed_at,
        );
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());
        let answer = explain_runtime_resolution(&recorded, &resolution.id().to_string()).unwrap();
        assert_eq!(answer.status, "resolved");
        assert_eq!(answer.provider, "oci");
        assert_eq!(answer.realization_class.as_deref(), Some("oci-rootfs"));
        assert_eq!(answer.platform.get("os").map(String::as_str), Some("linux"));
        assert_eq!(
            answer.platform.get("architecture").map(String::as_str),
            Some("amd64")
        );
        assert_eq!(
            answer.provenance.get("source").map(String::as_str),
            Some(source)
        );
        assert_eq!(
            answer.provenance.get("layer-count").map(String::as_str),
            Some("3")
        );
        assert_eq!(
            answer
                .provenance
                .get("resolved-index-digest")
                .map(String::as_str),
            Some(index)
        );

        let rendered = render_runtime_resolution(&answer);
        assert!(rendered.contains("provider: oci"), "{rendered}");
        assert!(rendered.contains("  platform:"), "{rendered}");
        assert!(rendered.contains("    os: linux"), "{rendered}");
        assert!(rendered.contains("    architecture: amd64"), "{rendered}");
        assert!(rendered.contains("  provenance:"), "{rendered}");
        assert!(
            rendered.contains(&format!("    source: {source}")),
            "{rendered}"
        );
        assert!(rendered.contains("    config-digest:"), "{rendered}");
        assert!(rendered.contains("    layer-count: 3"), "{rendered}");
        assert!(
            rendered.contains(&format!("    resolved-index-digest: {index}")),
            "{rendered}"
        );

        let json = serde_json::to_string(&answer).unwrap();
        for forbidden in ["Basic ", "Authorization", "password", "username", "token"] {
            assert!(!rendered.contains(forbidden), "{rendered}");
            assert!(!json.contains(forbidden), "{json}");
        }

        // The same facts also render through `why waking`, not only through
        // `why runtime-resolution`.
        let waking_id = record_further_waking_with_result(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
            result.id(),
        );
        let recorded = reopen(root.path());
        let waking_answer = explain_waking(&recorded, &waking_id.to_string()).unwrap();
        let rendered_waking = render_waking(&waking_answer);
        assert!(
            rendered_waking.contains("provider: oci"),
            "{rendered_waking}"
        );
        assert!(
            rendered_waking.contains("realization: class oci-rootfs"),
            "{rendered_waking}"
        );
        assert!(
            rendered_waking.contains(&format!("source: {source}")),
            "{rendered_waking}"
        );
        let waking_json = serde_json::to_string(&waking_answer).unwrap();
        for forbidden in ["Basic ", "Authorization", "password", "username", "token"] {
            assert!(!rendered_waking.contains(forbidden), "{rendered_waking}");
            assert!(!waking_json.contains(forbidden), "{waking_json}");
        }
    }

    /// Each refusal code `crate::hermetic_resolution` and
    /// `crate::hermetic_provider` can produce -- including
    /// `oci_reference_unresolvable`, the code deliberately conflating a
    /// registry's "absent" and "unauthorized" answers -- renders a useful
    /// explanation of why no Waking exists: the code and the provider-stated
    /// provenance that explains it, never a distinction the registry itself
    /// did not draw.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn each_oci_refusal_code_renders_a_useful_explanation() {
        let source = "registry.example.test/base:v1";
        let codes: &[(&str, &[(&str, &str)])] = &[
            (
                "oci_reference_unresolvable",
                &[
                    ("provider", "oci"),
                    ("source", source),
                    ("detail", "registry answered: unauthorized"),
                ],
            ),
            (
                "oci_registry_unreachable",
                &[
                    ("provider", "oci"),
                    ("source", source),
                    ("detail", "no registry answered"),
                ],
            ),
            (
                "oci_reference_drifted",
                &[
                    ("provider", "oci"),
                    ("source", "registry.example.test/base@sha256:aaaa"),
                    (
                        "detail",
                        "resolved to sha256:cccc, which is neither the authored digest nor an \
                         index carrying it",
                    ),
                ],
            ),
            (
                "oci_userspace_unusable",
                &[
                    ("provider", "oci"),
                    ("source", source),
                    ("detail", "an image with no layers realizes no userspace"),
                ],
            ),
            (
                "oci_content_unavailable",
                &[
                    ("provider", "oci"),
                    ("source", source),
                    (
                        "detail",
                        "a layer blob did not agree with the digest naming it",
                    ),
                ],
            ),
            (
                "oci_materialization_failed",
                &[
                    ("provider", "oci"),
                    ("source", source),
                    ("detail", "the staging tree could not be written"),
                ],
            ),
            (
                "oci_source_absent",
                &[
                    ("provider", "oci"),
                    ("detail", "the pinned Runtime declares no OCI source"),
                ],
            ),
            (
                "oci_platform_unsupported",
                &[
                    ("provider", "oci"),
                    ("source", source),
                    (
                        "detail",
                        "image declares linux/arm64, this host executes linux/amd64",
                    ),
                ],
            ),
        ];

        refusals_render_useful_explanations(LINEAR, "build", "oci", codes);
    }

    /// N7: the generic inspection surface answers over a Nix-backed
    /// execution exactly as it does over OCI, and says the Nix-shaped things
    /// -- the authoritative `RuntimeResolution` and its result, the authored
    /// installable in the author's own spelling, the realized output path as
    /// the strong identity, the closure's size, Nix's own platform statement,
    /// which Nix answered and how it was found -- and then the Waking linkage:
    /// which attempt used which result.
    ///
    /// Two laws are measured here at the seam an operator actually reads,
    /// where a rendering that undid them would be indistinguishable from the
    /// records never having held them. No cache credential text: the Nix
    /// adapter reaches a substituter credential only through the tooling it
    /// invokes, never through anything durable. And no executor-local
    /// projection path: N3 projects every closure member at its own absolute
    /// store path, and none of those may render -- so the one store path in
    /// the whole answer is the identity itself.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn a_nix_realization_renders_its_installable_output_closure_and_waking_linkage() {
        let (root, ritual) = project(NIX_SOURCED);
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new("build").unwrap();
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();

        let output = "/nix/store/05zqk1m9wq2q3p9x8m4b6vy7hs0d1n2c-giwri-runtime";
        let (resolution, result) = admit_resolved_runtime_resolution(
            &content,
            &registry,
            runtime,
            "nix",
            nix_realization_facts(output, INSTALLABLE, 42),
            observed_at,
        );
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());
        let answer = explain_runtime_resolution(&recorded, &resolution.id().to_string()).unwrap();
        assert_eq!(answer.resolution, resolution.id().to_string());
        assert_eq!(
            answer.result.as_deref(),
            Some(result.id().to_string().as_str())
        );
        assert_eq!(answer.status, "resolved");
        assert_eq!(answer.provider, "nix");
        assert_eq!(answer.runtime, "env");
        assert_eq!(answer.realization_class.as_deref(), Some("nix-environment"));
        let identity = answer.identity.as_ref().expect("a stated identity");
        assert_eq!(identity.strength, "strong");
        assert_eq!(identity.identity.as_deref(), Some(output));
        assert_eq!(
            answer.platform.get("system").map(String::as_str),
            Some("x86_64-linux")
        );
        assert_eq!(
            answer.provenance.get("source").map(String::as_str),
            Some(INSTALLABLE)
        );
        assert_eq!(
            answer.provenance.get("closure-count").map(String::as_str),
            Some("42")
        );
        assert_eq!(
            answer
                .provenance
                .get("realization-tool-version")
                .map(String::as_str),
            Some("nix (Nix) 2.35.2")
        );
        assert_eq!(
            answer
                .provenance
                .get("realization-tool-origin")
                .map(String::as_str),
            Some("daemon-profile")
        );

        let rendered = render_runtime_resolution(&answer);
        assert!(rendered.contains("provider: nix"), "{rendered}");
        assert!(
            rendered.contains("as a 'nix-environment' realization"),
            "{rendered}"
        );
        assert!(
            rendered.contains(&format!("identity: strong {output}")),
            "{rendered}"
        );
        assert!(rendered.contains("    system: x86_64-linux"), "{rendered}");
        assert!(
            rendered.contains(&format!("    source: {INSTALLABLE}")),
            "{rendered}"
        );
        assert!(rendered.contains("    closure-count: 42"), "{rendered}");
        assert!(
            rendered.contains("    realization-tool-version: nix (Nix) 2.35.2"),
            "{rendered}"
        );
        assert!(
            rendered.contains("    realization-tool-origin: daemon-profile"),
            "{rendered}"
        );

        let json = serde_json::to_string(&answer).unwrap();
        for forbidden in [
            "netrc",
            "access-token",
            "Authorization",
            "password",
            "token",
        ] {
            assert!(!rendered.contains(forbidden), "{rendered}");
            assert!(!json.contains(forbidden), "{json}");
        }
        assert_eq!(
            rendered.matches("/nix/store/").count(),
            1,
            "the identity is the only store path an answer may carry: {rendered}"
        );
        assert_eq!(json.matches("/nix/store/").count(), 1, "{json}");

        // The Waking linkage: which attempt used which result, answered from
        // the recorded join alone.
        let waking_id = record_further_waking_with_result(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
            result.id(),
        );
        let recorded = reopen(root.path());
        let waking_answer = explain_waking(&recorded, &waking_id.to_string()).unwrap();
        assert_eq!(
            waking_answer.runtime.runtime_resolution_result,
            result.id().to_string()
        );
        assert_eq!(
            waking_answer.runtime.resolution.as_deref(),
            Some(resolution.id().to_string().as_str())
        );
        assert_eq!(waking_answer.runtime.status, "resolved");
        assert_eq!(waking_answer.runtime.provider.as_deref(), Some("nix"));
        assert_eq!(waking_answer.runtime.runtime_name.as_deref(), Some("env"));

        let rendered_waking = render_waking(&waking_answer);
        assert!(
            rendered_waking.contains("provider: nix"),
            "{rendered_waking}"
        );
        assert!(
            rendered_waking.contains(&format!(
                "realization: class nix-environment, identity {output}"
            )),
            "{rendered_waking}"
        );
        assert!(
            rendered_waking.contains(&format!("source: {INSTALLABLE}")),
            "{rendered_waking}"
        );
        assert!(
            rendered_waking.contains("closure-count: 42"),
            "{rendered_waking}"
        );
        assert!(
            rendered_waking.contains("system: x86_64-linux"),
            "{rendered_waking}"
        );
        assert_eq!(
            rendered_waking.matches("/nix/store/").count(),
            1,
            "{rendered_waking}"
        );
        let waking_json = serde_json::to_string(&waking_answer).unwrap();
        for forbidden in [
            "netrc",
            "access-token",
            "Authorization",
            "password",
            "token",
        ] {
            assert!(!rendered_waking.contains(forbidden), "{rendered_waking}");
            assert!(!waking_json.contains(forbidden), "{waking_json}");
        }
    }

    /// Every refusal code `crate::hermetic_store_resolution` and the Nix half
    /// of `crate::hermetic_provider` can produce renders a useful explanation
    /// of why no Waking exists -- including the four that are answers about
    /// the *tooling* rather than about the installable
    /// (`nix_tooling_unavailable`, `nix_realization_interrupted`,
    /// `nix_realization_overdue`, `nix_provenance_unstated`), and
    /// `nix_installable_unrealized`, the code deliberately conflating
    /// evaluation, substitution and build because Nix reports all three
    /// through one exit status.
    ///
    /// Every detail here is spelled as the adapter now assembles one, which is
    /// GIWRI's own words and never Nix's: the invocation GIWRI built, the
    /// status it read, and the shape it could not make sense of. Nix's own
    /// diagnostics reach no durable record at all -- the transport reads no
    /// standard error -- so a fixture detail quoting the tool would be
    /// measuring a rendering no operator can ever see. What such an operator
    /// does instead is run the rendered command, which is exact.
    #[test]
    // Nine codes, each with the detail the adapter actually assembles: the
    // table is the measurement, and shortening it would measure less.
    #[allow(clippy::too_many_lines)]
    fn each_nix_refusal_code_renders_a_useful_explanation() {
        let codes: &[(&str, &[(&str, &str)])] = &[
            (
                "nix_tooling_unavailable",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "no Nix installation was found; probed \
                         /nix/var/nix/profiles/default/bin/nix, /run/current-system/sw/bin/nix, \
                         /home/operator/.nix-profile/bin/nix",
                    ),
                ],
            ),
            (
                "nix_installable_unrealized",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "`nix build --out-link \
                         /srv/project/.giwri/runtime/nix-held-roots/\
                         01998a0a-4c31-7b2e-9d05-6f3a1c8e40b7 \
                         --print-out-paths --no-write-lock-file -- \
                         github:NixOS/nixpkgs/24.05#hello` exited 1",
                    ),
                ],
            ),
            (
                "nix_realization_interrupted",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "`nix build --out-link \
                         /srv/project/.giwri/runtime/nix-held-roots/\
                         01998a0a-4c31-7b2e-9d05-6f3a1c8e40b7 \
                         --print-out-paths --no-write-lock-file -- \
                         github:NixOS/nixpkgs/24.05#hello` was terminated by a signal and \
                         decided nothing",
                    ),
                ],
            ),
            (
                "nix_realization_overdue",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "`nix build --out-link \
                         /srv/project/.giwri/runtime/nix-held-roots/\
                         01998a0a-4c31-7b2e-9d05-6f3a1c8e40b7 \
                         --print-out-paths --no-write-lock-file -- \
                         github:NixOS/nixpkgs/24.05#hello` was still running after 3600 seconds \
                         and was ended, so it decided nothing",
                    ),
                ],
            ),
            (
                "nix_output_ambiguous",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "the realization printed 2 output paths; a Nix Runtime source names one \
                         executable environment",
                    ),
                ],
            ),
            (
                "nix_output_unusable",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "/nix/store/05zqk1m9wq2q3p9x8m4b6vy7hs0d1n2c-giwri-runtime has no bin/, \
                         so it is not the executable environment a Nix Runtime source names",
                    ),
                ],
            ),
            (
                "nix_closure_unstated",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "`nix-store --query --requisites \
                         /nix/store/05zqk1m9wq2q3p9x8m4b6vy7hs0d1n2c-giwri-runtime` exited 1",
                    ),
                ],
            ),
            (
                "nix_provenance_unstated",
                &[
                    ("provider", "nix"),
                    ("source", INSTALLABLE),
                    (
                        "detail",
                        "Nix stated 0 lines about its system, and a durable result records what \
                         the provider said or nothing at all",
                    ),
                ],
            ),
            (
                "nix_source_absent",
                &[
                    ("provider", "nix"),
                    ("detail", "the pinned Runtime declares no Nix source"),
                ],
            ),
        ];
        refusals_render_useful_explanations(NIX_SOURCED, "build", "nix", codes);
    }

    /// N7's second law: provider-resolution trouble is provider-resolution
    /// trouble. A Nix resolution that failed, and one that recorded no result
    /// at all, are both statements that *no Waking exists* -- and the answers
    /// say exactly that, in the provider's own vocabulary, never borrowing the
    /// Waking vocabulary of an attempt whose outcome is unknown. The contrast
    /// is measured in the same project: the one Waking there is sits over the
    /// one resolution that succeeded, and it is that Waking -- not either
    /// troubled resolution -- that renders potential execution.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn nix_provider_resolution_trouble_is_never_waking_failure_or_ambiguity() {
        let (root, ritual) = project(NIX_SOURCED);
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new("build").unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();

        let resolution_of = |content: &ContentStore<LocalObjectStore>,
                             registry: &DurableRecordRegistry| {
            let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
            let request = giwri_engine::ResolutionRequest::new(
                runtime,
                ExecutionContinuationId::generate(),
                ExecutorInstanceId::generate(),
            );
            let resolution = RuntimeResolution::new(
                RecordId::generate(RecordKind::RuntimeResolution),
                &request,
                provider_name("nix"),
                observed_at,
            );
            admit(
                content,
                registry,
                RuntimeResolution::DOMAIN,
                resolution.id(),
                &resolution.to_canonical_bytes(),
            );
            resolution
        };

        // One provider operation that refused, one that recorded nothing at
        // all, and one that succeeded and was used.
        let refused = resolution_of(&content, &registry);
        let refusal = giwri_engine::ProviderRefusal::new(
            provider_name("nix_installable_unrealized"),
            ProviderFacts::stating([
                (provider_name("provider"), provider_text("nix")),
                (provider_name("source"), provider_text(INSTALLABLE)),
                (
                    provider_name("detail"),
                    provider_text(
                        "`nix build --out-link \
                         /srv/project/.giwri/runtime/nix-held-roots/\
                         01998a0a-4c31-7b2e-9d05-6f3a1c8e40b7 \
                         --print-out-paths --no-write-lock-file -- \
                         github:NixOS/nixpkgs/24.05#hello` exited 1",
                    ),
                ),
            ]),
        );
        let failed = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            refused.id(),
            refusal,
            observed_at,
        );
        admit(
            &content,
            &registry,
            RuntimeResolutionResult::DOMAIN,
            failed.id(),
            &failed.to_canonical_bytes(),
        );
        let resultless = resolution_of(&content, &registry);
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
        let output = "/nix/store/05zqk1m9wq2q3p9x8m4b6vy7hs0d1n2c-giwri-runtime";
        let (_, used) = admit_resolved_runtime_resolution(
            &content,
            &registry,
            runtime,
            "nix",
            nix_realization_facts(output, INSTALLABLE, 42),
            observed_at,
        );
        drop(registry);
        drop(content);

        let waking_id = record_further_waking_with_result(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
            used.id(),
        );
        let recorded = reopen(root.path());

        // The vocabulary an attempt of unknown outcome renders in, and which
        // a provider operation may never borrow.
        let waking_vocabulary = [
            "no WakingResult is recorded",
            "potentially executed",
            "ambiguous_retry",
            "waking ",
        ];

        let refused_answer = explain_runtime_resolution(&recorded, &refused.id().to_string())
            .expect("a refused provider operation answers");
        assert_eq!(refused_answer.status, "failed");
        assert_eq!(
            refused_answer.failure_code.as_deref(),
            Some("nix_installable_unrealized")
        );
        let rendered = render_runtime_resolution(&refused_answer);
        assert!(
            rendered.contains("provider setup produced no Waking"),
            "{rendered}"
        );
        for borrowed in waking_vocabulary {
            assert!(!rendered.contains(borrowed), "{rendered}");
        }

        let resultless_answer = explain_runtime_resolution(&recorded, &resultless.id().to_string())
            .expect("a provider operation with no result answers");
        assert_eq!(resultless_answer.status, "ambiguous");
        assert_eq!(resultless_answer.result, None);
        assert_eq!(resultless_answer.failure_code, None);
        let rendered = render_runtime_resolution(&resultless_answer);
        assert_runtime_resolution_observation_times(&resultless_answer, &rendered);
        assert!(
            rendered.contains(
                "an ambiguous provider operation that proves no workflow payload may have run"
            ),
            "{rendered}"
        );
        for borrowed in waking_vocabulary {
            assert!(!rendered.contains(borrowed), "{rendered}");
        }

        // And the contrast: the one Waking in this project sits over the one
        // resolution that succeeded. Its own outcome is unknown, so it renders
        // the Waking ambiguity the provider answers never borrowed -- while
        // its runtime block still reads as a resolved provider operation.
        assert_eq!(recorded.wakings.len(), 1);
        let waking_answer = explain_waking(&recorded, &waking_id.to_string()).unwrap();
        assert_eq!(waking_answer.runtime.status, "resolved");
        assert_eq!(waking_answer.runtime.failure_code, None);
        let ambiguity = waking_answer.ambiguity.as_ref().expect("no result exists");
        assert_eq!(ambiguity.ambiguous_retry, "safe");
        let rendered_waking = render_waking(&waking_answer);
        assert!(
            rendered_waking.contains("no WakingResult is recorded"),
            "{rendered_waking}"
        );
        assert!(
            rendered_waking.contains("potentially executed"),
            "{rendered_waking}"
        );
        assert!(
            !rendered_waking.contains("nix_installable_unrealized"),
            "{rendered_waking}"
        );
    }

    /// M2.2's M3 seam, made operator-visible: two Wakings backed by two
    /// separate authoritative resolutions of the *same* mutable authored
    /// source render two different manifest digests, while the authored
    /// source renders identically on both -- the AAA/BBB law
    /// `agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md` §5 states,
    /// and `crate::hermetic_conformance::
    /// a_mutable_tag_may_resolve_differently_and_both_results_are_retained`
    /// measures end to end through the real registry fixture. This proves
    /// the rendering half: an operator inspecting two Wakings sees the
    /// digests differ and the source does not.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn two_wakings_render_different_oci_digests_for_one_mutable_authored_source() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let loaded = crate::document_loading::load(&ritual).unwrap();
        let name = giwri_grammar::Name::new("build").unwrap();
        let observed_at = ObservationTimestamp::new(0, ClockQuality::Unknown);
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();

        let source = "registry.example.test/base:latest";
        let aaa = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let bbb = "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
        let (first_resolution, first_result) = admit_resolved_runtime_resolution(
            &content,
            &registry,
            runtime,
            "oci",
            oci_realization_facts(aaa, source, None),
            observed_at,
        );
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &name).unwrap();
        let (second_resolution, second_result) = admit_resolved_runtime_resolution(
            &content,
            &registry,
            runtime,
            "oci",
            oci_realization_facts(bbb, source, None),
            observed_at,
        );

        // The same pinned Runtime definition backed both authoritative
        // operations -- the "authored source is unchanged" half of the claim,
        // at the identity `RuntimeResolution::runtime_definition` states --
        // even though each is its own distinct authoritative operation.
        assert_eq!(
            first_resolution.runtime_definition(),
            second_resolution.runtime_definition()
        );
        assert_ne!(
            first_resolution.id(),
            second_resolution.id(),
            "each authoritative operation is its own record"
        );
        drop(registry);
        drop(content);

        let first_waking = record_further_waking_with_result(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
            first_result.id(),
        );
        let second_waking = record_further_waking_with_result(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
            second_result.id(),
        );

        let recorded = reopen(root.path());
        let first_answer = explain_waking(&recorded, &first_waking.to_string()).unwrap();
        let second_answer = explain_waking(&recorded, &second_waking.to_string()).unwrap();

        assert_eq!(
            first_answer
                .runtime
                .identity
                .as_ref()
                .and_then(|identity| identity.identity.as_deref()),
            Some(aaa)
        );
        assert_eq!(
            second_answer
                .runtime
                .identity
                .as_ref()
                .and_then(|identity| identity.identity.as_deref()),
            Some(bbb)
        );
        assert_ne!(
            first_answer.runtime.identity, second_answer.runtime.identity,
            "the two Wakings recorded two different realizations"
        );
        assert_eq!(
            first_answer.runtime.provenance.get("source"),
            second_answer.runtime.provenance.get("source"),
            "the same mutable authored source is retained identically on both"
        );
        assert_eq!(
            first_answer.runtime.runtime_definition,
            second_answer.runtime.runtime_definition
        );

        let rendered_first = render_waking(&first_answer);
        let rendered_second = render_waking(&second_answer);
        assert!(
            rendered_first.contains(&format!("identity {aaa}")),
            "{rendered_first}"
        );
        assert!(
            rendered_second.contains(&format!("identity {bbb}")),
            "{rendered_second}"
        );
        assert!(!rendered_first.contains(bbb), "{rendered_first}");
        assert!(!rendered_second.contains(aaa), "{rendered_second}");
        assert!(
            rendered_first.contains(&format!("source: {source}")),
            "{rendered_first}"
        );
        assert!(
            rendered_second.contains(&format!("source: {source}")),
            "{rendered_second}"
        );
    }

    /// `why runtime-resolution`'s located rejections: malformed, unknown, and
    /// a real identity of the wrong record family.
    #[test]
    fn a_runtime_resolution_question_locates_malformed_unknown_and_wrong_family_identities() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());

        let malformed = explain_runtime_resolution(&recorded, "not-an-identity").unwrap_err();
        assert_eq!(
            crate::error_code::code(&malformed),
            "malformed_runtime_resolution_id"
        );
        assert_eq!(malformed.location(), "why.runtime-resolution");

        let unknown_id = RecordId::generate(RecordKind::RuntimeResolution).to_string();
        let unknown = explain_runtime_resolution(&recorded, &unknown_id).unwrap_err();
        assert_eq!(
            crate::error_code::code(&unknown),
            "unknown_runtime_resolution"
        );

        let real_waking = recorded.wakings.first().expect("a real Waking exists");
        let wrong_family =
            explain_runtime_resolution(&recorded, &real_waking.id().to_string()).unwrap_err();
        assert_eq!(
            crate::error_code::code(&wrong_family),
            "record_kind_mismatch"
        );
    }

    /// An attempt that recorded no result is potentially executed, and is
    /// rendered as exactly that under the policy it itself recorded.
    #[test]
    fn an_attempt_that_never_reported_is_rendered_as_potentially_executed() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let activation = ActivationId::generate();
        let ambiguous = record_further_waking(
            root.path(),
            &ritual,
            "build",
            activation,
            AttemptCoordinates::first(),
        );
        let recorded = reopen(root.path());

        // `safe` leaves the Activation unresolved and still attemptable, which
        // is the one row that authorizes another attempt without settling
        // anything.
        let row = explain_activation(&recorded, &activation.to_string()).unwrap();
        assert!(!row.terminal);
        assert!(row.authorizes_attempt);
        let rendered_row = render_activation(&row);
        assert!(
            rendered_row.contains("another attempt is authorized"),
            "{rendered_row}"
        );

        let answer = explain_waking(&recorded, &ambiguous.to_string()).unwrap();
        assert!(answer.result.is_none());
        let ambiguity = answer.ambiguity.as_ref().expect("an unreported attempt");
        assert!(
            ambiguity
                .no_fragment
                .as_deref()
                .is_some_and(|why| why.contains("died with the engine")),
            "why there is no fragment is said, not left as an absence: {ambiguity:?}"
        );
        assert!(ambiguity.fragment.is_none());
        assert_eq!(ambiguity.ambiguous_retry, "safe");
        assert!(ambiguity.replays);
        assert_eq!(ambiguity.successor_ordinal, Some(1));
        assert!(
            answer.inputs.is_none(),
            "this attempt's resolved set was never admitted, and absence is not invented"
        );

        let rendered = render_waking(&answer);
        assert!(rendered.contains("potentially executed"), "{rendered}");
        assert!(
            !rendered.contains("failed") && !rendered.contains("did not run"),
            "an unknown outcome is never rendered as a failure: {rendered}"
        );
        assert!(rendered.contains("names no admitted record"), "{rendered}");
        assert!(rendered.contains("may have executed"), "{rendered}");

        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(serde_json::from_str::<WhyWaking>(&json).unwrap(), answer);
        let row_json = serde_json::to_string(&row).unwrap();
        assert_eq!(
            serde_json::from_str::<WhyActivation>(&row_json).unwrap(),
            row
        );
    }

    /// `unsafe` blocks automatic replay and leaves the Activation unresolved
    /// and unattemptable, which the frontier row states and this reports.
    #[test]
    fn an_unsafe_ambiguous_attempt_reports_a_blocked_replay() {
        let (root, ritual) = project(UNSAFE_REPLAY);
        let activation = ActivationId::generate();
        let blocked = record_further_waking(
            root.path(),
            &ritual,
            "effectful",
            activation,
            AttemptCoordinates::first(),
        );
        let recorded = reopen(root.path());

        let answer = explain_waking(&recorded, &blocked.to_string()).unwrap();
        let ambiguity = answer.ambiguity.as_ref().expect("an unreported attempt");
        assert_eq!(ambiguity.ambiguous_retry, "unsafe");
        assert!(!ambiguity.replays);
        assert_eq!(ambiguity.successor_ordinal, None);

        let row = explain_activation(&recorded, &activation.to_string()).unwrap();
        assert_eq!(row.state, "ambiguous");
        assert!(!row.terminal);
        assert!(!row.authorizes_attempt);
        let rendered = render_activation(&row);
        assert!(rendered.contains("not terminal"), "{rendered}");
        assert!(
            rendered.contains("no further attempt is authorized"),
            "{rendered}"
        );
        assert!(rendered.contains("recorded no result"), "{rendered}");
    }

    #[test]
    fn a_resolved_activation_reports_its_row_its_attempts_and_its_resolution() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let activation = activation_on(&recorded, "resolved");

        let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
        assert_eq!(answer.state, "resolved");
        assert!(answer.terminal);
        assert!(!answer.authorizes_attempt);
        assert_eq!(answer.attempts.len(), 1);
        assert_eq!(answer.attempts[0].ordinal, 0);
        assert_eq!(answer.attempts[0].disposition, Some("resolved".to_owned()));
        let resolution = answer.resolution.as_ref().expect("a settled Activation");
        assert_eq!(resolution.basis, answer.attempts[0].waking);
        assert_eq!(
            resolution.basis_kind, "waking",
            "a reader routing on which kind of basis this is reads a field that says so"
        );
        assert!(answer.conflict.is_none());
        assert!(
            answer.reuse.is_none(),
            "a `never` Summon records no decision, and that absence is the explanation"
        );

        let rendered = render_activation(&answer);
        assert!(
            rendered.contains("frontier state 'resolved': terminal"),
            "{rendered}"
        );
        assert!(rendered.contains("  attempts:"), "{rendered}");
        assert!(rendered.contains("ended 'resolved'"), "{rendered}");
        assert!(rendered.contains("resolved by waking "), "{rendered}");
        assert_timestamp_rendering(&rendered, &["Waking authorization", "WakingResult"]);

        let json = serde_json::to_string(&answer).unwrap();
        let machine: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(machine["attempts"][0]["authorized_at_utc_ms"].is_number());
        assert_eq!(
            machine["attempts"][0]["authorization_clock_quality"],
            "unknown"
        );
        assert!(machine["attempts"][0]["result_observed_at_utc_ms"].is_number());
        assert_eq!(machine["attempts"][0]["result_clock_quality"], "unknown");
        assert!(machine["resolution"]["observed_at_utc_ms"].is_number());
        assert_eq!(machine["resolution"]["clock_quality"], "unknown");
        assert_eq!(
            serde_json::from_str::<WhyActivation>(&json).unwrap(),
            answer
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one real bounded-cycle execution verifies both repeated-visit lineage and the exact exhausted back-edge explanation"
    )]
    fn a_repeated_activation_explains_its_obligation_route_and_carry_lineage() {
        const BOUNDED: &str = concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"why-bounded\"\nentries = [\"review\"]\n\n",
            "[ritual.argument.rounds]\nkind = \"json\"\n",
            "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 2\n\n",
            "[ritual.summon.review]\ncommand = [\"true\"]\n",
            "max_visits = { from = \"invocation.rounds\" }\n",
            "carry.plan = { kind = \"tree\", first = \"project.capture\", next = \"fold.plan\" }\n",
            "carry.rounds = { kind = \"json\", first = \"invocation.rounds\", next = \"fold.assessment\" }\n",
            "input = [{ from = \"visit.plan\", target = \"/in/plan\", access = \"read\" }]\n",
            "policy.resolved = [\"check\"]\n\n",
            "[ritual.summon.check]\ncommand = [\"true\"]\n",
            "policy.resolved = [\"fold\"]\n\n",
            "[ritual.summon.fold]\ncommand = [\"sh\", \"-c\", \"mkdir -p out/plan && echo next > out/plan/plan.txt && printf '{\\\"again\\\":true}' > out/assessment.json\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.plan = { path = \"/out/plan\", kind = \"tree\" }\n",
            "slots.assessment = { path = \"/out/assessment.json\", kind = \"json\", shape = { type = \"object\", fields = { again = { type = \"boolean\" } } } }\n",
            "input = [{ from = \"visit.plan\", target = \"/in/plan\", access = \"read\" }]\n",
            "route = [{ when = { output = \"assessment.again\", eq = true }, to = [\"review\"] }]\n",
        );
        let (root, ritual) = project(BOUNDED);
        let _ = awaken(root.path(), &ritual, &[]);
        let mut recorded = reopen(root.path());
        let graph_instance = recorded.graph_instances[0].id().to_string();
        let instance = run(
            true,
            root.path(),
            RecordedQuestion::GraphInstance,
            &graph_instance,
        )
        .expect("the bounded run explains its pinned invocation arguments");
        let instance: serde_json::Value = serde_json::from_str(&instance).unwrap();
        assert_eq!(
            instance["payload"]["invocation_arguments"][0]["name"],
            "rounds"
        );
        assert_eq!(instance["payload"]["invocation_arguments"][0]["json"], "2");

        let first_check = recorded
            .activations
            .iter()
            .find(|activation| activation.summon().as_str() == "check")
            .expect("the resolved review policy admits its check successor");
        let policy_explanation =
            explain_activation(&recorded, &first_check.activation_id().to_string())
                .expect("the admitted successor explains its legacy policy decision");
        let policy_route = policy_explanation
            .provenance
            .as_ref()
            .and_then(|provenance| {
                provenance
                    .obligations
                    .iter()
                    .find_map(|obligation| obligation.route_decision.as_ref())
            })
            .expect("the entry obligation retains its source RouteDecision");
        assert_eq!(policy_route.route_site, "review");
        assert_eq!(policy_route.matching, "policy_disposition");
        assert_eq!(policy_route.disposition.as_deref(), Some("resolved"));
        assert_eq!(policy_route.requested_targets, ["check"]);
        assert_eq!(policy_route.admitted_targets, ["check"]);
        let policy_rendered = render_activation(&policy_explanation);
        assert!(policy_rendered.contains("matched policy_disposition (resolved)"));
        assert!(policy_rendered.contains("requested [check], admitted [check]"));

        let second_visit = recorded
            .loop_visits
            .iter()
            .find(|visit| visit.cycle_entry().as_str() == "review" && visit.ordinal() == 2)
            .expect("visit two is recorded");
        let first_visit = recorded
            .loop_visits
            .iter()
            .find(|visit| visit.cycle_entry().as_str() == "review" && visit.ordinal() == 1)
            .expect("visit one is recorded");
        let first_visit_answer = why_loop_visit(&recorded, first_visit.id())
            .expect("the first visit explains its invocation-origin carry");
        assert!(first_visit_answer.carries.iter().any(|carry| {
            carry.name == "rounds"
                && carry.stage == "first"
                && matches!(
                    &carry.origin,
                    WhyLoopCarryOrigin::InvocationArgument { argument, .. }
                        if argument == "rounds"
                )
        }));
        let activation = recorded
            .activations
            .iter()
            .find(|activation| {
                activation.summon().as_str() == "review"
                    && activation.loop_visit() == Some(second_visit.id())
            })
            .expect("the repeated entry Activation names visit two");

        let answer = explain_activation(&recorded, &activation.activation_id().to_string())
            .expect("the recorded route and visit lineage explain the Activation");
        let provenance = answer
            .provenance
            .as_ref()
            .expect("run provenance is present");
        let visit = provenance
            .loop_visit
            .as_ref()
            .expect("cycle visit is present");
        assert_eq!(visit.ordinal, 2);
        assert_eq!(visit.budget, 2);
        assert!(visit.previous_visit.is_some());
        assert!(visit.back_edge_decision.is_some());
        let previous_visit = visit.previous_visit.as_ref().unwrap();
        assert!(visit.carries.iter().any(|carry| {
            carry.name == "plan"
                && carry.stage == "next"
                && matches!(
                    &carry.origin,
                    WhyLoopCarryOrigin::ActivationResolution {
                        slot,
                        visit: source_visit,
                        ..
                    } if slot == "plan" && source_visit == previous_visit
                )
        }));
        assert!(visit.carries.iter().any(|carry| {
            carry.name == "rounds"
                && carry.stage == "next"
                && matches!(
                    &carry.origin,
                    WhyLoopCarryOrigin::ActivationResolution { slot, .. }
                        if slot == "assessment"
                )
        }));
        let edge = provenance
            .obligations
            .iter()
            .find(|obligation| obligation.target == "review")
            .expect("the repeated Activation owns its admitted back-edge obligation");
        let route = edge
            .route_decision
            .as_ref()
            .expect("the obligation names the route that admitted it");
        assert_eq!(route.route_site, "fold");
        assert_eq!(route.matching, "rules");
        assert_eq!(route.matched_rules.len(), 1);
        assert!(route.evaluated_facts.iter().any(|fact| {
            fact.kind == "resolution_value" && fact.selector.as_deref() == Some("assessment.again")
        }));

        let rendered = render_activation(&answer);
        assert!(
            rendered.contains("bounded cycle 'review' visit 2 of 2"),
            "{rendered}"
        );
        assert!(rendered.contains("back-edge RouteDecision"), "{rendered}");
        assert!(rendered.contains("carry 'plan'"), "{rendered}");
        assert!(rendered.contains("RouteDecision"), "{rendered}");
        assert!(rendered.contains("matched rule"), "{rendered}");
        assert!(rendered.contains("selector assessment.again"), "{rendered}");

        let exhausted_source = recorded
            .activations
            .iter()
            .find(|activation| {
                activation.summon().as_str() == "fold"
                    && activation.loop_visit() == Some(second_visit.id())
            })
            .expect("the final visit's fold Activation requests another visit");
        let exhaustion =
            explain_activation(&recorded, &exhausted_source.activation_id().to_string())
                .expect("the terminal request is explained from its durable facts");
        let provenance = exhaustion.provenance.as_ref().unwrap();
        assert_eq!(provenance.exhaustions.len(), 1);
        assert_eq!(provenance.exhaustions[0].route_site, "fold");
        assert_eq!(provenance.exhaustions[0].requested_target, "review");
        assert_eq!(provenance.exhaustions[0].cycle_entry, "review");
        assert_eq!(provenance.exhaustions[0].visit, 2);
        assert_eq!(provenance.exhaustions[0].max_visits, 2);

        // Persisted record decoders check each fact's shape, while the query
        // still fails closed if a selected history is missing the typed link
        // that gives an exhaustion its cycle scope.
        let exhaustion_occurrence = recorded
            .terminal_occurrences
            .iter()
            .find(|occurrence| {
                occurrence.category() == giwri_engine::TerminalOccurrenceCategory::Exhausted
            })
            .expect("the refused back edge has an exhaustion occurrence")
            .clone();
        let continuation = recorded
            .continuations
            .iter()
            .find(|continuation| continuation.id() == exhaustion_occurrence.continuation())
            .expect("the exhaustion belongs to the root continuation")
            .clone();

        // Competing durable claims for one source/site key are rejected
        // before selecting an exhaustion, even when one claim looks usable.
        let decision = recorded
            .route_decisions
            .iter()
            .find(|decision| {
                decision.source_activation() == exhausted_source.activation_id()
                    && decision.route_site().as_str() == "fold"
                    && decision.visit() == Some(second_visit.id())
                    && decision
                        .requested_targets()
                        .iter()
                        .any(|target| target.as_str() == "review")
                    && !decision
                        .admitted_targets()
                        .contains(&giwri_grammar::Name::new("review").unwrap())
            })
            .expect("the occurrence names its governing route decision")
            .clone();
        let exhausted_decision = decision.id();
        assert_eq!(
            exhaustion_occurrence.cause(),
            TerminalOccurrenceCause::ExhaustedRoute {
                decision: exhausted_decision,
            }
        );
        recorded.route_decisions.push(decision.clone());
        let error = why_route_exhaustions(&recorded, exhausted_source.activation_id()).unwrap_err();
        assert!(error.to_string().contains("competing RouteDecision claims"));
        recorded.route_decisions.pop();

        let decision_index = recorded
            .route_decisions
            .iter()
            .position(|candidate| candidate.id() == decision.id())
            .unwrap();
        let removed = recorded.route_decisions.remove(decision_index);
        let error = why_route_exhaustions(&recorded, exhausted_source.activation_id()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("exhaustion occurrence names no RouteDecision")
        );
        recorded.route_decisions.insert(decision_index, removed);

        let mismatched_path = TerminalOccurrenceRecord::new(
            exhaustion_occurrence.id(),
            &continuation,
            TerminalOccurrencePath::ClosedRoute {
                decision: decision.id(),
            },
            TerminalOccurrenceCause::ExhaustedRoute {
                decision: decision.id(),
            },
            exhaustion_occurrence.visit(),
            exhaustion_occurrence.cohort(),
            exhaustion_occurrence.category(),
        )
        .expect("the persisted record validates the typed path and cause members");
        recorded.terminal_occurrences = vec![mismatched_path];
        let error = why_route_exhaustions(&recorded, exhausted_source.activation_id()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("no matching requested back edge")
        );

        let without_visit = TerminalOccurrenceRecord::new(
            exhaustion_occurrence.id(),
            &continuation,
            exhaustion_occurrence.path().clone(),
            exhaustion_occurrence.cause(),
            None,
            exhaustion_occurrence.cohort(),
            exhaustion_occurrence.category(),
        )
        .unwrap();
        recorded.terminal_occurrences = vec![without_visit];
        let error = why_route_exhaustions(&recorded, exhausted_source.activation_id()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("exhaustion occurrence has no LoopVisit")
        );

        let unknown_visit = RecordId::generate(RecordKind::LoopVisit);
        let with_unknown_visit = TerminalOccurrenceRecord::new(
            exhaustion_occurrence.id(),
            &continuation,
            exhaustion_occurrence.path().clone(),
            exhaustion_occurrence.cause(),
            Some(unknown_visit),
            exhaustion_occurrence.cohort(),
            exhaustion_occurrence.category(),
        )
        .unwrap();
        recorded.terminal_occurrences = vec![with_unknown_visit];
        let error = why_route_exhaustions(&recorded, exhausted_source.activation_id()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("exhaustion occurrence names no LoopVisit")
        );

        let wrong_target = TerminalOccurrenceRecord::new(
            exhaustion_occurrence.id(),
            &continuation,
            TerminalOccurrencePath::RequestedEdge {
                decision: decision.id(),
                target: giwri_grammar::Name::new("not-review").unwrap(),
            },
            exhaustion_occurrence.cause(),
            exhaustion_occurrence.visit(),
            exhaustion_occurrence.cohort(),
            exhaustion_occurrence.category(),
        )
        .unwrap();
        recorded.terminal_occurrences = vec![wrong_target];
        let error = why_route_exhaustions(&recorded, exhausted_source.activation_id()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("disagrees with its RouteDecision or visit ceiling")
        );

        let error = why_loop_visit(&recorded, unknown_visit).unwrap_err();
        assert!(error.to_string().contains("Activation names no LoopVisit"));

        let rendered = render_activation(&exhaustion);
        assert!(
            rendered.contains("requested back edge to 'review' on visit 2 of 2"),
            "{rendered}"
        );
        assert!(
            rendered.contains("no next Activation or Waking was admitted"),
            "{rendered}"
        );
    }

    /// An Activation resolved by exact substitution reports the row, the
    /// decision, and where its values came from — and reports no attempt,
    /// because there was none.
    #[test]
    fn a_substituted_activation_reports_its_decision_and_its_source() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let source = recorded
            .resolutions
            .iter()
            .find(|resolution| resolution.basis().waking().is_some())
            .expect("the run resolved something")
            .id();

        let activation = ActivationId::generate();
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let key = giwri_engine::ReuseKey::of_recorded(
            &giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::ReuseKey,
                b"a contract",
            )
            .to_string(),
        )
        .expect("a contract digest is a key");
        let decision = ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            activation,
            Some(key),
            giwri_engine::ReuseAnswer::Hit {
                source,
                witnesses: 2,
            },
        );
        let resolution = giwri_engine::ActivationResolution::of_substitution(
            RecordId::generate(RecordKind::ActivationResolution),
            activation,
            source,
            Vec::new(),
        );
        giwri_engine::record_substitution(content.as_ref(), &registry, &decision, &resolution)
            .expect("the substitution group records");
        drop(registry);

        let recorded = reopen(root.path());
        let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
        assert_eq!(answer.state, "substitution_resolved");
        assert!(answer.terminal);
        assert!(!answer.authorizes_attempt);
        assert!(
            answer.attempts.is_empty(),
            "no process ran, so no attempt was authorized"
        );
        let settled = answer.resolution.as_ref().expect("a settled Activation");
        assert_eq!(settled.basis_kind, "substitution");
        assert_eq!(settled.basis, source.to_string());
        assert_timestamp(settled.observed_at_utc_ms, settled.clock_quality.as_deref());

        let reuse = answer.reuse.as_ref().expect("a recorded decision");
        assert_eq!(reuse.outcome, "hit");
        assert_eq!(reuse.source, Some(source.to_string()));
        assert_eq!(reuse.witnesses, Some(2));
        assert_eq!(reuse.reason, None);
        assert_eq!(reuse.key, Some(key.to_string()));
        assert!(reuse.statement.contains("2 distinct witnesses"));
        assert_timestamp(reuse.observed_at_utc_ms, reuse.clock_quality.as_deref());

        let rendered = render_activation(&answer);
        assert!(
            rendered.contains("frontier state 'substitution_resolved': terminal"),
            "{rendered}"
        );
        assert!(
            rendered.contains("resolved by exact substitution from"),
            "{rendered}"
        );
        assert!(
            rendered.contains("exact reuse: substituted from"),
            "{rendered}"
        );
        assert_timestamp_rendering(&rendered, &["Activation resolution", "reuse decision"]);
        assert!(
            rendered.contains("no Waking was ever authorized for it"),
            "{rendered}"
        );

        let json = serde_json::to_string(&answer).unwrap();
        let machine: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_timestamp_absent_json(
            &machine,
            "terminal_observed_at_utc_ms",
            "terminal_clock_quality",
        );
        assert_timestamp_json(
            &machine["resolution"],
            "observed_at_utc_ms",
            "clock_quality",
        );
        assert_timestamp_json(&machine["reuse"], "observed_at_utc_ms", "clock_quality");
        assert_eq!(
            serde_json::from_str::<WhyActivation>(&json).unwrap(),
            answer
        );
    }

    /// An `exact` miss is explained by the reason its decision recorded, in a
    /// closed vocabulary an operator can act on.
    #[test]
    fn an_exact_miss_reports_which_eligibility_test_refused() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let activation = activation_on(&recorded, "resolved");

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let decision = ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            activation,
            None,
            giwri_engine::ReuseAnswer::Miss {
                reason: giwri_engine::MissReason::SourceUnconfined,
            },
        );
        let body = content
            .preserve(ReuseDecision::DOMAIN, &decision.to_canonical_bytes())
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(decision.id(), body).unwrap();
        transaction.finalize().unwrap();
        drop(registry);

        let recorded = reopen(root.path());
        let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
        let reuse = answer.reuse.as_ref().expect("a recorded decision");
        assert_eq!(reuse.outcome, "miss");
        assert_eq!(reuse.reason, Some("source_unconfined".to_owned()));
        assert_eq!(reuse.source, None);
        assert_eq!(reuse.witnesses, None);
        assert!(
            render_activation(&answer).contains("source_unconfined"),
            "the reason reaches the operator"
        );
    }

    #[test]
    fn activation_renderer_includes_route_and_join_admission_details() {
        let answer = WhyActivation {
            activation: "activation".to_owned(),
            observed_at_utc_ms: None,
            clock_quality: None,
            terminal_observed_at_utc_ms: None,
            terminal_clock_quality: None,
            state: "resolved".to_owned(),
            statement: "resolved".to_owned(),
            terminal: true,
            authorizes_attempt: false,
            attempts: Vec::new(),
            resolution: None,
            reuse: None,
            conflict: None,
            provenance: Some(WhyActivationProvenance {
                graph_instance: "graph".to_owned(),
                continuation: "continuation".to_owned(),
                summon: "join".to_owned(),
                origin: "incoming_edges".to_owned(),
                selected: None,
                selection: None,
                incoming_edges: Vec::new(),
                obligations: vec![
                    WhyActivationObligation {
                        record: "edge".to_owned(),
                        source: Some("route".to_owned()),
                        target: "join".to_owned(),
                        visit: None,
                        cohort: None,
                        bindings: Vec::new(),
                        route_decision: Some(WhyRouteDecision {
                            record: "route-decision".to_owned(),
                            route_site: "route".to_owned(),
                            terminal_fate: "terminal".to_owned(),
                            matching: "rules".to_owned(),
                            disposition: Some("resolved".to_owned()),
                            matched_rules: vec![serde_json::json!({"rule": "success"})],
                            evaluated_facts: vec![WhyEvaluatedRouteFact {
                                kind: "output_value".to_owned(),
                                source: "resolution".to_owned(),
                                member: Some("slot".to_owned()),
                                selector: Some("result.ok".to_owned()),
                            }],
                            requested_targets: vec!["join".to_owned()],
                            admitted_targets: vec!["join".to_owned()],
                            waking_result: None,
                        }),
                    },
                    WhyActivationObligation {
                        record: "legacy-edge".to_owned(),
                        source: None,
                        target: "join".to_owned(),
                        visit: None,
                        cohort: None,
                        bindings: Vec::new(),
                        route_decision: None,
                    },
                ],
                join_decision: Some("join-decision".to_owned()),
                loop_visit: None,
                exhaustions: Vec::new(),
                admission: None,
            }),
        };

        let rendered = render_activation(&answer);

        assert!(rendered.contains("matched rule {\"rule\":\"success\"}"));
        assert!(rendered.contains("selector result.ok"));
        assert!(rendered.contains("admitted by AND-join decision join-decision"));
    }

    #[test]
    fn legacy_observation_times_stay_absent_from_activation_why() {
        let answer = WhyActivation {
            activation: "activation".to_owned(),
            observed_at_utc_ms: None,
            clock_quality: None,
            terminal_observed_at_utc_ms: None,
            terminal_clock_quality: None,
            state: "resolved".to_owned(),
            statement: "resolved".to_owned(),
            terminal: true,
            authorizes_attempt: false,
            attempts: Vec::new(),
            resolution: Some(WhyResolution {
                record: "resolution".to_owned(),
                basis_kind: "waking".to_owned(),
                basis: "waking".to_owned(),
                observed_at_utc_ms: None,
                clock_quality: None,
            }),
            reuse: Some(WhyReuse {
                record: "reuse".to_owned(),
                outcome: "miss".to_owned(),
                key: None,
                source: None,
                witnesses: None,
                reason: Some("source_unconfined".to_owned()),
                statement: "not reused".to_owned(),
                observed_at_utc_ms: None,
                clock_quality: None,
            }),
            conflict: Some(WhyConflictSummary {
                record: "conflict".to_owned(),
                nodes: Vec::new(),
                observed_at_utc_ms: None,
                clock_quality: None,
            }),
            provenance: None,
        };

        let machine = serde_json::to_value(&answer).unwrap();
        assert!(machine.get("observed_at_utc_ms").is_none());
        assert!(machine.get("terminal_observed_at_utc_ms").is_none());
        for fact in ["resolution", "reuse", "conflict"] {
            assert!(machine[fact].get("observed_at_utc_ms").is_none());
            assert!(machine[fact].get("clock_quality").is_none());
        }
        let human = render_activation(&answer);
        assert!(!human.contains("observed at"), "{human}");
    }

    /// Several attempts at one Activation are reported in recorded ordinal
    /// order, each naming the attempt it follows.
    #[test]
    fn a_multi_attempt_activation_reports_every_attempt_with_its_ordinal() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let first = reopen(root.path());
        let activation = first
            .wakings
            .iter()
            .find(|waking| waking.summon().as_str() == "build")
            .unwrap()
            .activation();
        let previous = waking_of(&first, "build");
        let second = record_further_waking(
            root.path(),
            &ritual,
            "build",
            activation,
            AttemptCoordinates::after(1, previous),
        );

        let recorded = reopen(root.path());
        let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
        assert_eq!(
            answer
                .attempts
                .iter()
                .map(|attempt| attempt.ordinal)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert_eq!(answer.attempts[0].previous_waking, None);
        assert_eq!(
            answer.attempts[1].previous_waking,
            Some(previous.to_string())
        );
        assert_eq!(answer.attempts[1].disposition, None);
        let machine = serde_json::to_value(&answer).unwrap();
        assert!(machine["attempts"][1]["authorized_at_utc_ms"].is_number());
        assert!(
            machine["attempts"][1]
                .get("result_observed_at_utc_ms")
                .is_none()
        );

        let later = explain_waking(&recorded, &second.to_string()).unwrap();
        assert_eq!(later.attempt_ordinal, 1);
        assert_eq!(later.previous_waking, Some(previous.to_string()));
        let rendered = render_waking(&later);
        assert!(
            rendered.contains("attempt 1, following waking "),
            "{rendered}"
        );
    }

    #[test]
    fn an_input_conflicted_activation_renders_its_whole_deterministic_witness() {
        let (root, ritual) = project(CONTRADICTS);
        assert!(
            !awaken(root.path(), &ritual, &["a", "b", "c", "d"]),
            "an Activation whose inputs contradict does not resolve"
        );
        let recorded = reopen(root.path());
        let activation = activation_on(&recorded, "input_conflicted");

        let row = explain_activation(&recorded, &activation.to_string()).unwrap();
        assert_eq!(row.state, "input_conflicted");
        assert!(row.terminal);
        assert!(!row.authorizes_attempt);
        assert!(
            row.attempts.is_empty(),
            "an input conflict is decided before any Waking exists"
        );
        assert!(row.resolution.is_none());
        let summary = row.conflict.as_ref().expect("a witnessed contradiction");
        assert_eq!(summary.nodes, vec!["/shared.txt", "/t/missing.txt"]);
        assert_timestamp(summary.observed_at_utc_ms, summary.clock_quality.as_deref());
        assert_timestamp(
            row.terminal_observed_at_utc_ms,
            row.terminal_clock_quality.as_deref(),
        );
        let rendered_row = render_activation(&row);
        assert!(
            rendered_row.contains("no Waking was ever authorized for it"),
            "{rendered_row}"
        );
        assert!(
            rendered_row
                .contains("witnesses 2 contradicting pair(s) at: /shared.txt, /t/missing.txt"),
            "{rendered_row}"
        );
        assert_timestamp_rendering(&rendered_row, &["input conflict", "terminal disposition"]);

        let row_json = serde_json::to_string(&row).unwrap();
        let row_machine: serde_json::Value = serde_json::from_str(&row_json).unwrap();
        assert_timestamp_json(
            &row_machine,
            "terminal_observed_at_utc_ms",
            "terminal_clock_quality",
        );
        assert_timestamp_json(
            &row_machine["conflict"],
            "observed_at_utc_ms",
            "clock_quality",
        );
        assert_eq!(
            serde_json::from_str::<WhyActivation>(&row_json).unwrap(),
            row
        );

        let answer = explain_input_conflict(&recorded, &activation.to_string()).unwrap();
        assert_eq!(answer.record, summary.record);
        assert_eq!(answer.overlaps.len(), 2);
        assert_timestamp(answer.observed_at_utc_ms, answer.clock_quality.as_deref());

        let same_node = &answer.overlaps[0];
        assert_eq!(same_node.relation, "equal");
        assert_eq!(same_node.node, "/shared.txt");
        assert_eq!(same_node.disagreement, "content");
        assert_eq!(same_node.first.target, "/shared.txt");
        assert_eq!(same_node.second.target, "/shared.txt");
        assert_eq!(same_node.first.access, "read");
        assert_eq!(same_node.first.source, "resolution");
        let held = same_node.held.as_ref().expect("the node holds a value");
        assert_eq!(held.kind, "file");
        assert_ne!(held.content, same_node.asserted.content);

        let inside_tree = &answer.overlaps[1];
        assert_eq!(inside_tree.relation, "contains");
        assert_eq!(inside_tree.node, "/t/missing.txt");
        assert_eq!(inside_tree.disagreement, "absent");
        assert!(
            inside_tree.held.is_none(),
            "a witness must not spell absence as a value"
        );
        assert_eq!(inside_tree.first.value.kind, "directory");

        let rendered = render_input_conflict(&answer);
        assert!(
            rendered.starts_with(&format!("activation {activation} was terminalized")),
            "{rendered}"
        );
        assert!(rendered.contains("2 contradicting pair(s):"), "{rendered}");
        assert!(rendered.contains("[equal]"), "{rendered}");
        assert!(rendered.contains("[contains]"), "{rendered}");
        assert_timestamp_rendering(&rendered, &["input conflict"]);
        assert!(rendered.contains("holds nothing but"), "{rendered}");

        let json = serde_json::to_string(&answer).unwrap();
        let machine: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_timestamp_json(&machine, "observed_at_utc_ms", "clock_quality");
        assert_eq!(
            serde_json::from_str::<WhyInputConflict>(&json).unwrap(),
            answer
        );

        let surface = run(
            true,
            root.path(),
            RecordedQuestion::InputConflict,
            &activation.to_string(),
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&surface).unwrap();
        assert_eq!(value["payload"]["overlaps"][1]["disagreement"], "absent");
    }

    /// Recording a value and publishing it are separate facts with separate
    /// identities, and a Waking's explanation is only ever about the first.
    #[test]
    fn a_waking_explanation_never_describes_a_later_publication() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let captured = crate::capture_command::run(true, root.path(), &mut Vec::new()).unwrap();
        let tree = serde_json::from_str::<serde_json::Value>(&captured).unwrap()["payload"]["tree"]
            .as_str()
            .unwrap()
            .to_owned();
        let destination = TempDir::new().unwrap();
        let (published, sound) = crate::publish_command::run(
            true,
            root.path(),
            &tree,
            &destination.path().join("out"),
            giwri_engine::PublicationMode::Safe,
            None,
        )
        .unwrap();
        assert!(sound, "{published}");

        let recorded = reopen(root.path());
        let answer =
            explain_waking(&recorded, &waking_of(&recorded, "report").to_string()).unwrap();
        let rendered = render_waking(&answer);
        assert!(
            !rendered.to_lowercase().contains("publish"),
            "recording is not publication: {rendered}"
        );
        let json = serde_json::to_string(&answer).unwrap();
        assert!(!json.to_lowercase().contains("publish"), "{json}");

        // And the publication that did happen is a separate record with its
        // own identity, which no Waking or terminal fact names.
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content).unwrap();
        let attempts = registry
            .enumerate(Some(RecordKind::PublishAttempt))
            .unwrap();
        assert_eq!(attempts.len(), 1);
        let attempt = attempts[0].id().to_string();
        assert_ne!(attempt, answer.record);
        assert_ne!(
            attempt,
            answer.result.as_ref().expect("a reported attempt").record
        );
    }

    #[test]
    fn an_unreadable_identity_is_a_located_error_for_every_question() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());

        let waking = explain_waking(&recorded, "not-an-identity").unwrap_err();
        assert_eq!(waking.location(), "why.waking");
        assert_eq!(crate::error_code::code(&waking), "malformed_observation_id");
        assert!(
            waking
                .to_string()
                .contains("Waking identities are version 7"),
            "{waking}"
        );

        let activation = explain_activation(&recorded, "not-an-identity").unwrap_err();
        assert_eq!(activation.location(), "why.activation");
        assert_eq!(
            crate::error_code::code(&activation),
            "malformed_observation_id"
        );

        let conflict = explain_input_conflict(&recorded, "not-an-identity").unwrap_err();
        assert_eq!(conflict.location(), "why.input-conflict");
    }

    #[test]
    fn an_unrecorded_identity_is_a_located_error_naming_the_family_asked_about() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let absent = WakingId::generate().to_string();

        let waking = explain_waking(&recorded, &absent).unwrap_err();
        assert_eq!(crate::error_code::code(&waking), "unknown_waking");
        assert!(
            waking.to_string().contains("no recorded Waking"),
            "{waking}"
        );

        let activation = explain_activation(&recorded, &absent).unwrap_err();
        assert_eq!(crate::error_code::code(&activation), "unknown_activation");
    }

    /// A durable observation identity says nothing about which family admitted
    /// it, so only the recorded facts can tell a caller they asked the wrong
    /// question — and the answer names both families.
    #[test]
    fn an_identity_of_the_other_family_is_a_distinct_located_error() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let waking = waking_of(&recorded, "build").to_string();
        let activation = activation_on(&recorded, "resolved").to_string();

        let asked_activation = explain_activation(&recorded, &waking).unwrap_err();
        assert_eq!(
            crate::error_code::code(&asked_activation),
            "record_kind_mismatch"
        );
        assert!(
            asked_activation.to_string().contains("Waking family")
                && asked_activation.to_string().contains("Activation family"),
            "{asked_activation}"
        );

        let asked_conflict = explain_input_conflict(&recorded, &waking).unwrap_err();
        assert_eq!(asked_conflict.location(), "why.input-conflict");
        assert_eq!(
            crate::error_code::code(&asked_conflict),
            "record_kind_mismatch"
        );

        let asked_waking = explain_waking(&recorded, &activation).unwrap_err();
        assert_eq!(
            crate::error_code::code(&asked_waking),
            "record_kind_mismatch"
        );
        assert!(
            asked_waking.to_string().contains("Activation family"),
            "{asked_waking}"
        );
    }

    #[test]
    fn asking_for_a_conflict_an_activation_never_had_names_the_row_it_is_on() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let activation = activation_on(&recorded, "resolved");

        let error = explain_input_conflict(&recorded, &activation.to_string()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "activation_not_conflicted");
        assert!(error.to_string().contains("leave it 'resolved'"), "{error}");
    }

    /// Both halves of the substrate are opened before any question is asked,
    /// and either one refusing is the same located rejection.
    #[test]
    fn an_engine_substrate_that_cannot_be_opened_is_a_located_error() {
        // A held project root whose engine-private root is occupied by a file:
        // the root itself is a directory this test holds, so what fails is the
        // object layout beneath it rather than the resolution above it.
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            ),
            "a file where the engine-private root belongs",
        )
        .unwrap();

        let objects = Recorded::read("why.waking", &held(directory.path())).unwrap_err();
        assert_eq!(
            crate::error_code::code(&objects),
            "unwritable_engine_substrate"
        );

        // The object layout opens; the registry's own file is occupied by a
        // directory of the same name.
        let blocked = TempDir::new().unwrap();
        fs::create_dir_all(
            blocked
                .path()
                .join(
                    giwri_domain::EnginePrivateRoot::giwri_state()
                        .location()
                        .as_str(),
                )
                .join("store")
                .join("registry.giwri"),
        )
        .unwrap();
        let registry = Recorded::read("why.waking", &held(blocked.path())).unwrap_err();
        assert_eq!(
            crate::error_code::code(&registry),
            "unwritable_engine_substrate"
        );
    }

    /// Every preserved object file beneath `objects`, in walk order.
    fn object_files(objects: &Path) -> Vec<std::path::PathBuf> {
        let mut found = Vec::new();
        for entry in fs::read_dir(objects).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                found.extend(object_files(&path));
            } else {
                found.push(path);
            }
        }
        found
    }

    /// Where the project's preserved objects live.
    fn objects_root(root: &Path) -> std::path::PathBuf {
        root.join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store")
        .join("objects")
    }

    /// Sets every preserved object file beneath `objects` to `mode`, leaving
    /// the directory structure walkable.
    ///
    /// Sealing the directory itself would stop the substrate from being opened
    /// at all, which is a different failure; sealing the bodies leaves an
    /// openable store that cannot answer, which is the one this exercises.
    fn seal_objects(objects: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;

        for entry in fs::read_dir(objects).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                seal_objects(&path, mode);
            } else {
                let mut permissions = fs::metadata(&path).unwrap().permissions();
                permissions.set_mode(mode);
                fs::set_permissions(&path, permissions).unwrap();
            }
        }
    }

    /// A store that cannot answer leaves recovered history unknown rather than
    /// empty, and an unknown history answers no question at all.
    #[test]
    fn recorded_history_that_cannot_be_read_is_a_located_error() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let objects = objects_root(root.path());

        seal_objects(&objects, 0o000);
        let error = Recorded::read("why.waking", &held(root.path())).unwrap_err();
        seal_objects(&objects, 0o644);

        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert_eq!(error.location(), "why.waking");
    }

    /// A `RuntimeResolutionResult` body that will not decode is a located
    /// rejection, distinct from every other family's own decode failure: the
    /// R7 `RuntimeResolution`/`RuntimeResolutionResult` reads are ordinary
    /// trusted reads and refuse exactly the way every other family already
    /// does.
    #[test]
    fn an_undecodable_runtime_resolution_result_is_a_located_error() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let preserved = content
            .preserve(RuntimeResolutionResult::DOMAIN, b"not a canonical body")
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction
            .admit(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                preserved,
            )
            .unwrap();
        transaction.finalize().unwrap();
        drop(registry);
        drop(content);

        let error = Recorded::read("why.waking", &held(root.path())).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
    }

    #[test]
    fn an_undecodable_terminal_occurrence_is_a_located_error() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let preserved = content
            .preserve(TerminalOccurrenceRecord::DOMAIN, b"not a canonical body")
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction
            .admit(
                RecordId::generate(RecordKind::TerminalOccurrence),
                preserved,
            )
            .unwrap();
        transaction.finalize().unwrap();
        drop(registry);
        drop(content);

        let error = Recorded::read("why.activation", &held(root.path())).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert_eq!(error.location(), "why.activation");
    }

    #[test]
    fn an_undecodable_execution_continuation_is_a_located_error() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let preserved = content
            .preserve(ExecutionContinuationRecord::DOMAIN, b"not a canonical body")
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction
            .admit(
                RecordId::generate(RecordKind::ExecutionContinuation),
                preserved,
            )
            .unwrap();
        transaction.finalize().unwrap();
        drop(registry);
        drop(content);

        let error = Recorded::read("why.graph-instance", &held(root.path())).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
    }

    #[test]
    fn an_undecodable_definition_history_record_is_a_located_error() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let preserved = content
            .preserve(
                giwri_history::RitualRevision::DOMAIN,
                b"not a canonical RitualRevision body",
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction
            .admit(RecordId::generate(RecordKind::RitualRevision), preserved)
            .unwrap();
        transaction.finalize().unwrap();
        drop(registry);
        drop(content);

        let error = Recorded::read("why.graph-instance", &held(root.path())).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
    }

    /// The frontier is reconstructed by the ordinary verifier, which walks
    /// *every* admission — including families this surface never decodes. A
    /// project whose execution records all read back is still a project no
    /// question can be answered about when the rest of its history does not
    /// verify, and it fails closed rather than answering from the half that
    /// happened to be readable.
    #[test]
    fn history_that_verifies_no_longer_answers_no_question_at_all() {
        use std::os::unix::fs::PermissionsExt as _;

        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let objects = objects_root(root.path());
        let execution_bodies = object_files(&objects);

        crate::capture_command::run(true, root.path(), &mut Vec::new())
            .expect("the project root is observable");
        let sealed: Vec<std::path::PathBuf> = object_files(&objects)
            .into_iter()
            .filter(|path| !execution_bodies.contains(path))
            .collect();
        assert!(
            !sealed.is_empty(),
            "a Capture preserves content the execution records did not"
        );
        for path in &sealed {
            let mut permissions = fs::metadata(path).unwrap().permissions();
            permissions.set_mode(0o000);
            fs::set_permissions(path, permissions).unwrap();
        }

        let error = Recorded::read("why.activation", &held(root.path())).unwrap_err();

        for path in &sealed {
            let mut permissions = fs::metadata(path).unwrap().permissions();
            permissions.set_mode(0o644);
            fs::set_permissions(path, permissions).unwrap();
        }

        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert_eq!(error.location(), "why.activation");
    }

    /// The whole surface end to end, in both output modes.
    #[test]
    fn every_question_answers_through_the_command_surface_in_both_modes() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let waking = waking_of(&recorded, "report").to_string();
        let activation = activation_on(&recorded, "resolved").to_string();

        let human = run(false, root.path(), RecordedQuestion::Waking, &waking).unwrap();
        assert!(human.starts_with("waking "), "{human}");

        let machine = run(true, root.path(), RecordedQuestion::Waking, &waking).unwrap();
        let value: serde_json::Value = serde_json::from_str(&machine).unwrap();
        assert_eq!(value["protocol_version"], 1);
        assert_eq!(value["payload"]["summon"], "report");

        let row = run(
            false,
            root.path(),
            RecordedQuestion::Activation,
            &activation,
        )
        .unwrap();
        assert!(row.contains("frontier state 'resolved'"), "{row}");

        let row_json = run(true, root.path(), RecordedQuestion::Activation, &activation).unwrap();
        let value: serde_json::Value = serde_json::from_str(&row_json).unwrap();
        assert_eq!(value["payload"]["state"], "resolved");

        let refused = run(
            true,
            root.path(),
            RecordedQuestion::InputConflict,
            &activation,
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&refused),
            "activation_not_conflicted"
        );

        let waking_record = recorded
            .wakings
            .iter()
            .find(|record| record.summon().as_str() == "report")
            .expect("the report Waking was just recorded")
            .runtime_resolution_result();
        let resolution_id = recorded
            .runtime_resolution_result(waking_record)
            .expect("the report Waking's own result is recorded")
            .resolution()
            .to_string();
        let resolution_human = run(
            false,
            root.path(),
            RecordedQuestion::RuntimeResolution,
            &resolution_id,
        )
        .unwrap();
        assert!(resolution_human.contains("resolved"), "{resolution_human}");

        let resolution_machine = run(
            true,
            root.path(),
            RecordedQuestion::RuntimeResolution,
            &resolution_id,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&resolution_machine).unwrap();
        assert_eq!(value["payload"]["status"], "resolved");
    }

    #[test]
    fn graph_instance_question_answers_with_pinned_origins_in_both_modes() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let graph_instance = reopen(root.path()).graph_instances[0].id().to_string();

        let graph_human = run(
            false,
            root.path(),
            RecordedQuestion::GraphInstance,
            &graph_instance,
        )
        .unwrap();
        assert!(graph_human.contains(&format!("graph instance {graph_instance}")));
        assert!(graph_human.contains("entry root: selected (automatic_sole_entry)"));
        assert!(graph_human.contains("<- build (summon) satisfied the AND-join"));

        let graph_machine = run(
            true,
            root.path(),
            RecordedQuestion::GraphInstance,
            &graph_instance,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&graph_machine).unwrap();
        assert_admission_capture_time(&value, &graph_human);
        assert_eq!(value["payload"]["graph_instance"], graph_instance);
        assert_eq!(
            value["payload"]["project"],
            "01920000-0000-7000-8000-000000000001"
        );
        assert_eq!(value["payload"]["source"]["kind"], "project_relative");
        assert_eq!(value["payload"]["source"]["matches_loaded_text"], true);
        assert_eq!(value["payload"]["definition_text"]["content"], LINEAR);
        assert_eq!(
            value["payload"]["continuations"].as_array().unwrap().len(),
            1
        );
        let continuation = &value["payload"]["continuations"][0];
        assert!(continuation["observed_at_utc_ms"].is_number());
        assert_eq!(continuation["clock_quality"], "unknown");
        assert_eq!(value["payload"]["branches"].as_array().unwrap().len(), 1);
        let configuration: serde_json::Value = serde_json::from_str(
            value["payload"]["effective_configuration"]["content"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(configuration["selection_source"], "automatic_sole_entry");
        let activations = value["payload"]["activations"].as_array().unwrap();
        let root_activation = activations
            .iter()
            .find(|row| row["summon"] == "build")
            .unwrap();
        assert!(root_activation["observed_at_utc_ms"].is_number());
        assert_eq!(root_activation["clock_quality"], "unknown");
        assert_eq!(root_activation["provenance"]["origin"], "entry");
        assert_eq!(root_activation["provenance"]["selected"], true);
        let activation_id = root_activation["activation"].as_str().unwrap();
        let activation_machine = run(
            true,
            root.path(),
            RecordedQuestion::Activation,
            activation_id,
        )
        .unwrap();
        let activation_value: serde_json::Value =
            serde_json::from_str(&activation_machine).unwrap();
        assert_eq!(
            activation_value["payload"]["observed_at_utc_ms"],
            root_activation["observed_at_utc_ms"]
        );
        assert_eq!(activation_value["payload"]["clock_quality"], "unknown");
        let activation_human = run(
            false,
            root.path(),
            RecordedQuestion::Activation,
            activation_id,
        )
        .unwrap();
        assert!(activation_human.contains("advisory, not causal order"));
        let consumer = activations
            .iter()
            .find(|row| row["summon"] == "report")
            .unwrap();
        assert_eq!(consumer["provenance"]["origin"], "incoming_edges");
        assert_eq!(
            consumer["provenance"]["incoming_edges"][0]["producer"],
            "build"
        );
        assert_eq!(
            consumer["provenance"]["incoming_edges"][0]["activated"],
            true
        );
    }

    #[test]
    fn graph_instance_question_reads_its_pinned_invocation_argument() {
        let (root, recorded) = recorded_with_invocation_argument();
        let graph_instance = recorded.graph_instances[0].id().to_string();

        let machine = run(
            true,
            root.path(),
            RecordedQuestion::GraphInstance,
            &graph_instance,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&machine).unwrap();

        assert_eq!(
            value["payload"]["invocation_arguments"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            value["payload"]["invocation_arguments"][0]["name"],
            "region"
        );
        assert_eq!(
            value["payload"]["invocation_arguments"][0]["json"],
            "\"west\""
        );
    }

    #[test]
    fn graph_instance_query_rejects_duplicate_root_invocation_records() {
        let (_root, mut recorded) = recorded_with_invocation_argument();
        let instance = recorded.graph_instances[0].id().to_string();
        let pinned = recorded
            .invocation_values
            .first()
            .expect("the fixture pins one root invocation")
            .clone();
        recorded.invocation_values.push(pinned);

        let error = explain_graph_instance(&recorded, &instance).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("multiple matching InvocationValues facts"),
            "{error}"
        );
    }

    #[test]
    fn absent_invocation_value_pin_explains_as_no_arguments() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let recorded = reopen(root.path());

        assert_eq!(
            load_graph_instance_invocation_arguments(
                &recorded,
                None,
                RecordedQuestion::GraphInstance.location(),
            )
            .unwrap()
            .len(),
            0
        );
    }

    #[test]
    fn absent_pinned_invocation_content_is_a_located_history_error() {
        let (_root, mut recorded) = recorded_with_invocation_argument();
        let original = recorded.invocation_values[0].clone();
        let absent = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::JsonValue,
            b"not preserved in this project",
        );
        recorded.invocation_values[0] = invocation_record_with_value_digest(&original, absent);

        let error = load_graph_instance_invocation_arguments(
            &recorded,
            Some(&recorded.invocation_values[0]),
            RecordedQuestion::GraphInstance.location(),
        )
        .unwrap_err();

        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert!(error.to_string().contains(&absent.to_string()), "{error}");
    }

    #[test]
    fn malformed_pinned_invocation_json_is_a_located_history_error() {
        let (root, mut recorded) = recorded_with_invocation_argument();
        recorded.content = Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let original = recorded.invocation_values[0].clone();
        let malformed = b"not a JSON value";
        let digest = recorded
            .content
            .preserve(giwri_domain::DigestDomain::JsonValue, malformed)
            .unwrap()
            .digest();
        recorded.invocation_values[0] = invocation_record_with_value_digest(&original, digest);

        let instance = recorded.graph_instances[0].id().to_string();
        let error = explain_graph_instance(&recorded, &instance).unwrap_err();

        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert!(error.to_string().contains("not canonical JSON"), "{error}");
    }

    #[test]
    fn noncanonical_pinned_invocation_json_is_refused() {
        let (root, mut recorded) = recorded_with_invocation_argument();
        recorded.content = Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let original = recorded.invocation_values[0].clone();
        let noncanonical = b"\"west\" ";
        let digest = recorded
            .content
            .preserve(giwri_domain::DigestDomain::JsonValue, noncanonical)
            .unwrap()
            .digest();
        recorded.invocation_values[0] = invocation_record_with_value_digest(&original, digest);

        let error = load_graph_instance_invocation_arguments(
            &recorded,
            Some(&recorded.invocation_values[0]),
            RecordedQuestion::GraphInstance.location(),
        )
        .unwrap_err();

        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert!(
            error.to_string().contains("not canonically encoded"),
            "{error}"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the graph-instance branch fixture verifies sibling provenance is never flattened into one continuation"
    )]
    fn graph_instance_query_keeps_sibling_continuations_as_separate_branches() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));

        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let root_records = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .unwrap();
        assert_eq!(
            root_records.len(),
            1,
            "the fresh run has one root continuation"
        );
        let parent = root_records
            .first()
            .expect("the fresh run admitted its root continuation");
        let parent_id = parent.id();
        let graph_instance = parent.graph_instance();
        let recovery = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            ExecutionContinuationId::from_uuid(parent_id.as_uuid()).unwrap(),
            &Promised::nothing(),
        )
        .unwrap();
        let inherited_cut = recovery.segments()[0].record_ids().to_vec();
        drop(recovery);

        for _ in 0..2 {
            let child = ExecutionContinuationRecord::child(
                RecordId::generate(RecordKind::ExecutionContinuation),
                graph_instance,
                parent_id,
                inherited_cut.clone(),
            )
            .unwrap();
            let body = child.to_canonical_bytes();
            let preserved = content
                .preserve(ExecutionContinuationRecord::DOMAIN, &body)
                .unwrap();
            let mut transaction = registry.begin().unwrap();
            transaction.admit(child.id(), preserved).unwrap();
            transaction.finalize().unwrap();
        }
        drop(registry);
        drop(content);

        let graph_instance = graph_instance.to_string();
        let report = run_report_anchored(true, &held(root.path()), &graph_instance).unwrap();
        let report: serde_json::Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report["payload"]["branches"].as_array().unwrap().len(), 2);
        assert_eq!(report["payload"]["outcome"]["successes"], 1);
        assert_eq!(
            report["payload"]["branches"]
                .as_array()
                .unwrap()
                .iter()
                .map(|branch| branch["outcome"]["successes"].as_u64().unwrap())
                .sum::<u64>(),
            2,
            "each leaf reports its composed lineage, while the instance total deduplicates the shared terminal occurrence"
        );
        let human = run_report_anchored(false, &held(root.path()), &graph_instance).unwrap();
        assert!(human.contains("ritual succeeded: 1 successes out of 1 terminal occurrence"));
        assert_eq!(human.matches("branch succeeded:").count(), 2);
        let rendered = run(
            true,
            root.path(),
            RecordedQuestion::GraphInstance,
            &graph_instance,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        let continuations = value["payload"]["continuations"].as_array().unwrap();
        assert_eq!(continuations.len(), 3);
        assert_eq!(
            continuations
                .iter()
                .filter(|continuation| continuation["parent"] == parent_id.to_string())
                .count(),
            2
        );
        let branches = value["payload"]["branches"].as_array().unwrap();
        assert_eq!(branches.len(), 2);
        assert!(branches.iter().all(|branch| {
            branch["lineage"].as_array().unwrap().len() == 2
                && branch["segments"].as_array().unwrap()[1]["records"]
                    .as_array()
                    .unwrap()
                    .is_empty()
        }));
        for branch in branches {
            let root = &branch["segments"].as_array().unwrap()[0];
            let records = root["records"].as_array().unwrap();
            let activations = root["activations"].as_array().unwrap();
            let wakings = root["wakings"].as_array().unwrap();
            assert!(
                !activations.is_empty(),
                "root-owned Activations are visible: {root}"
            );
            assert!(!wakings.is_empty(), "root-owned Wakings are visible");
            for owned in activations.iter().chain(wakings) {
                assert_eq!(
                    records.iter().filter(|record| *record == owned).count(),
                    1,
                    "each segment lists its direct Activation/Waking exactly once"
                );
            }
            let child = &branch["segments"].as_array().unwrap()[1];
            assert_eq!(
                child["activations"].as_array().unwrap().as_slice(),
                &[] as &[serde_json::Value]
            );
            assert_eq!(
                child["wakings"].as_array().unwrap().as_slice(),
                &[] as &[serde_json::Value]
            );
        }
        assert!(
            value["payload"]["activations"]
                .as_array()
                .unwrap()
                .is_empty(),
            "forked branch state is reported only under explicit leaves"
        );
    }

    #[test]
    fn graph_instance_query_refuses_a_persisted_child_with_a_missing_frontier_member() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));

        let content = Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let roots = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .unwrap();
        assert_eq!(
            roots.len(),
            1,
            "the completed run has one root continuation"
        );
        let parent = &roots[0];
        let absent = RecordId::generate(RecordKind::Waking);
        let child = ExecutionContinuationRecord::child(
            RecordId::generate(RecordKind::ExecutionContinuation),
            parent.graph_instance(),
            parent.id(),
            vec![absent],
        )
        .unwrap();
        let preserved = content
            .preserve(
                ExecutionContinuationRecord::DOMAIN,
                &child.to_canonical_bytes(),
            )
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(child.id(), preserved).unwrap();
        transaction.finalize().unwrap();
        let before = registry.enumerate(None).unwrap();
        drop(registry);
        drop(content);

        let error = run(
            true,
            root.path(),
            RecordedQuestion::GraphInstance,
            &parent.graph_instance().to_string(),
        )
        .expect_err("the missing cut member must prevent a branch explanation");
        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert!(error.to_string().contains(&absent.to_string()), "{error}");

        let report_error = run_report_anchored(
            true,
            &held(root.path()),
            &parent.graph_instance().to_string(),
        )
        .expect_err("the report outcome must reject the same incomplete branch history");
        assert!(
            report_error.to_string().contains(&absent.to_string()),
            "{report_error}"
        );

        let content = Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let registry = DurableRecordRegistry::create(root.path(), content).unwrap();
        assert_eq!(registry.enumerate(None).unwrap(), before);
    }

    /// The historical query reads exact retained source bytes and the typed
    /// locator from CAS/registry state, even after the working file disappears.
    #[test]
    fn graph_instance_query_uses_the_pinned_source_after_the_ritual_is_removed() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let anchor = held(root.path());
        let recorded = Recorded::read("test", &anchor).unwrap();
        let graph_instance = recorded.graph_instances[0].id().to_string();
        fs::remove_file(&ritual).unwrap();

        let explained = explain_graph_instance(&recorded, &graph_instance).unwrap();
        assert_eq!(explained.definition_text.content, LINEAR);
        assert_eq!(explained.source.kind, "project_relative");
        assert_eq!(explained.source.path, "r.toml");
        assert!(render_graph_instance(&explained).contains("admission Capture source bytes match"));

        let answer = run(
            true,
            root.path(),
            RecordedQuestion::GraphInstance,
            &graph_instance,
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(value["payload"]["definition_text"]["content"], LINEAR);
        assert_eq!(value["payload"]["source"]["path"], "r.toml");
        assert_eq!(value["payload"]["source"]["matches_loaded_text"], true);
        assert!(value["payload"]["project"].is_string());
    }

    #[test]
    fn graph_instance_query_retains_and_reports_an_external_local_path() {
        let (root, _) = project(LINEAR);
        let external = tempfile::tempdir().unwrap();
        let ritual = external.path().join("external.r.toml");
        fs::write(&ritual, LINEAR).unwrap();
        assert!(awaken(root.path(), &ritual, &[]));

        let anchor = held(root.path());
        let recorded = Recorded::read("test", &anchor).unwrap();
        let instance = recorded.graph_instances[0].id().to_string();
        let explained = explain_graph_instance(&recorded, &instance).unwrap();
        assert_eq!(explained.definition_text.content, LINEAR);
        assert_eq!(explained.source.kind, "external_local_path");
        assert_eq!(explained.source.path, ritual.display().to_string());
        let rendered = render_graph_instance(&explained);
        assert!(rendered.contains("from external_local_path"));
        assert!(rendered.contains(&ritual.display().to_string()));
        assert!(!rendered.contains("admission Capture source bytes"));
    }

    #[test]
    fn graph_instance_query_refuses_a_missing_typed_definition_association() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let mut recorded = reopen(root.path());
        let existing = recorded.graph_instances[0].clone();
        let absent_revision = RecordId::generate(RecordKind::RitualRevision);
        recorded.graph_instances[0] = GraphInstanceRecord::new(
            existing.id(),
            existing.definition_text(),
            existing
                .normalized_ritual()
                .expect("a producer-routed instance"),
            existing.normalized_fault_overlay(),
            existing.normalized_run_metadata(),
            existing
                .elaborated_graph()
                .expect("a producer-routed instance"),
            existing.effective_configuration(),
            existing.admission_capture(),
            existing.admission_tree(),
            existing.source().clone(),
            existing.started_at(),
            existing.executor_profile(),
            existing.giwri_version(),
            Some(absent_revision),
        )
        .unwrap();

        let error = explain_graph_instance(&recorded, &existing.id().to_string()).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "unreadable_recorded_history"
        );
        assert!(error.to_string().contains("no admitted RitualRevision"));
    }

    #[test]
    fn graph_instance_query_refuses_incoherent_roots_captures_and_pinned_bytes() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let graph_instance = reopen(root.path()).graph_instances[0].id().to_string();

        let mut recorded = reopen(root.path());
        recorded.continuations.clear();
        let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("exactly one admitted root continuation")
        );

        let mut recorded = reopen(root.path());
        let root_continuation = recorded.continuations[0].clone();
        recorded.continuations.push(root_continuation);
        let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("exactly one admitted root continuation")
        );

        let mut recorded = reopen(root.path());
        recorded.captures.clear();
        let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
        assert!(error.to_string().contains("no admission Capture"));

        let mut recorded = reopen(root.path());
        let old = recorded.graph_instances[0].clone();
        recorded.graph_instances[0] = rebuild_graph_instance(
            &old,
            old.definition_text(),
            old.effective_configuration(),
            giwri_domain::ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"other tree"),
            old.ritual_revision(),
        );
        let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("does not agree with its pinned tree and cause")
        );

        let mut recorded = reopen(root.path());
        let old = recorded.graph_instances[0].clone();
        let absent_definition = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::DefinitionText,
            b"not in CAS",
        );
        recorded.graph_instances[0] = rebuild_graph_instance(
            &old,
            absent_definition,
            old.effective_configuration(),
            old.admission_tree(),
            old.ritual_revision(),
        );
        assert!(explain_graph_instance(&recorded, &graph_instance).is_err());

        let mut recorded = reopen(root.path());
        let old = recorded.graph_instances[0].clone();
        let content = ContentStore::new(
            LocalObjectStore::create(root.path()).expect("the project store can be reopened"),
        );
        let invalid_definition = content
            .preserve(giwri_domain::DigestDomain::DefinitionText, &[0xff])
            .unwrap()
            .digest();
        recorded.content = Arc::new(content);
        recorded.graph_instances[0] = rebuild_graph_instance(
            &old,
            invalid_definition,
            old.effective_configuration(),
            old.admission_tree(),
            old.ritual_revision(),
        );
        let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
        assert!(error.to_string().contains("invalid utf-8"), "{error}");

        let mut recorded = reopen(root.path());
        let old = recorded.graph_instances[0].clone();
        let content = ContentStore::new(
            LocalObjectStore::create(root.path()).expect("the project store can be reopened"),
        );
        let invalid_configuration = content
            .preserve(giwri_domain::DigestDomain::EffectiveConfiguration, &[0xff])
            .unwrap()
            .digest();
        recorded.content = Arc::new(content);
        recorded.graph_instances[0] = rebuild_graph_instance(
            &old,
            old.definition_text(),
            invalid_configuration,
            old.admission_tree(),
            old.ritual_revision(),
        );
        let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
        assert!(error.to_string().contains("invalid utf-8"), "{error}");
    }

    #[test]
    fn optional_digest_spelling_preserves_present_and_absent_values() {
        let present = ContentDigest::compute(
            giwri_domain::DigestDomain::NormalizedFaultOverlay,
            b"fault overlay",
        );
        assert_eq!(digest_spelling(Some(present)), Some(present.to_string()));
        assert_eq!(digest_spelling(None), None);
    }

    #[test]
    fn graph_instance_query_refuses_missing_configuration_bytes() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let mut recorded = reopen(root.path());
        let old = recorded.graph_instances[0].clone();
        let absent_configuration = ContentDigest::compute(
            giwri_domain::DigestDomain::EffectiveConfiguration,
            b"not preserved",
        );
        recorded.graph_instances[0] = rebuild_graph_instance(
            &old,
            old.definition_text(),
            absent_configuration,
            old.admission_tree(),
            old.ritual_revision(),
        );
        let cas_root = TempDir::new().unwrap();
        let retained_definition =
            ContentStore::new(LocalObjectStore::create(cas_root.path()).unwrap());
        retained_definition
            .preserve(
                giwri_domain::DigestDomain::DefinitionText,
                LINEAR.as_bytes(),
            )
            .unwrap();
        recorded.content = Arc::new(retained_definition);

        let error = explain_graph_instance(&recorded, &old.id().to_string()).unwrap_err();
        assert!(error.to_string().contains("no preserved value is stored"));
    }

    #[test]
    fn graph_instance_query_requires_an_instance_admission_capture_cause() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        crate::capture_command::run(false, root.path(), &mut Vec::new()).unwrap();

        let mut recorded = reopen(root.path());
        let standalone = recorded
            .captures
            .iter()
            .find(|capture| {
                matches!(
                    capture.authority().invocation(),
                    InvocationCause::Direct { .. }
                )
            })
            .unwrap()
            .clone();
        let old = recorded.graph_instances[0].clone();
        recorded.graph_instances[0] = GraphInstanceRecord::new(
            old.id(),
            old.definition_text(),
            old.normalized_ritual().expect("a producer-routed instance"),
            old.normalized_fault_overlay(),
            old.normalized_run_metadata(),
            old.elaborated_graph().expect("a producer-routed instance"),
            old.effective_configuration(),
            standalone.id(),
            standalone.tree(),
            old.source().clone(),
            old.started_at(),
            old.executor_profile(),
            old.giwri_version(),
            old.ritual_revision(),
        )
        .unwrap();

        let error = explain_graph_instance(&recorded, &old.id().to_string()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("does not agree with its pinned tree and cause")
        );
    }

    #[test]
    fn graph_instance_query_refuses_a_semantically_mismatched_history_association() {
        let (root, ritual) = project(LINEAR);
        let manifest = giwri_grammar::ProjectConfig::parse(
            &fs::read_to_string(root.path().join("giwri.toml")).unwrap(),
        )
        .unwrap();
        let mut lore = giwri_lore::LoreStore::initialize(root.path()).unwrap();
        let registration = lore
            .track(
                &crate::provenance::invocation_authority(manifest.project.id),
                &giwri_grammar::Name::new("ci").unwrap(),
                "r.toml",
                LINEAR,
            )
            .unwrap();
        let grimoire = registration.grimoire.as_record_id();
        let bloodline = registration
            .continuation
            .as_ref()
            .unwrap()
            .bloodline
            .as_record_id();
        drop(lore);
        fs::write(
            root.path().join("giwri.toml"),
            format!(
                "giwri_schema = \"0.5.1\"\n[project]\nid = \"{}\"\nname = \"p\"\n[capture]\ninclude = [\"r.toml\"]\n[ritual.ci]\npath = \"r.toml\"\ngrimoire = \"{grimoire}\"\ndefault_bloodline = \"{bloodline}\"\n",
                manifest.project.id
            ),
        )
        .unwrap();
        let anchor = held(root.path());
        let mut unexpected_question = |_: &crate::history_association::AssociationQuestion| {
            Err("a unique semantic match must not prompt".to_owned())
        };
        assert!(
            unexpected_question(&crate::history_association::AssociationQuestion::NoBinding)
                .is_err()
        );
        assert!(
            crate::awaken_command::run_anchored_with_association(
                &anchor,
                &ritual,
                &[],
                &[],
                true,
                &[],
                crate::history_association::AssociationRequest::Automatic,
                &mut unexpected_question,
                None,
                &mut Vec::new(),
            )
            .unwrap()
            .1
        );
        let mut recorded = Recorded::read("test", &anchor).unwrap();
        let old = recorded.graph_instances[0].clone();
        recorded.graph_instances[0] = GraphInstanceRecord::new(
            old.id(),
            old.definition_text(),
            ContentDigest::compute(
                giwri_domain::DigestDomain::NormalizedDefinition,
                b"mismatch",
            ),
            old.normalized_fault_overlay(),
            old.normalized_run_metadata(),
            old.elaborated_graph().expect("a producer-routed instance"),
            old.effective_configuration(),
            old.admission_capture(),
            old.admission_tree(),
            old.source().clone(),
            old.started_at(),
            old.executor_profile(),
            old.giwri_version(),
            old.ritual_revision(),
        )
        .unwrap();

        let error = explain_graph_instance(&recorded, &old.id().to_string()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("semantic RitualRevision association does not match")
        );
    }

    #[cfg(unix)]
    #[test]
    fn external_local_path_output_uses_the_lossless_recorded_path_spelling() {
        use std::os::unix::ffi::OsStringExt;

        let non_utf8 =
            std::path::PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/r\xff.toml".to_vec()));
        assert_eq!(
            giwri_engine::source_path_spelling(&non_utf8),
            "/tmp/r%FF.toml"
        );
        assert_eq!(
            giwri_engine::source_path_spelling(std::path::Path::new("/tmp/literal%FF.toml")),
            "/tmp/literal%25FF.toml",
            "a literal percent escape remains distinct from an encoded raw path byte"
        );
    }

    #[test]
    fn activation_provenance_explains_unselected_roots_and_skipped_and_joins() {
        let (root, ritual) = project(CONTRADICTS);
        assert!(
            !awaken(root.path(), &ritual, &["a"]),
            "the selected path has a terminal input conflict"
        );
        let recorded = reopen(root.path());
        let unselected = recorded
            .activations
            .iter()
            .find(|activation| activation.summon().as_str() == "b")
            .expect("all declared entry roots are durably visited")
            .activation_id();

        let answer = explain_activation(&recorded, &unselected.to_string()).unwrap();
        assert_eq!(answer.state, "no_attempt_authorized");
        let provenance = answer.provenance.as_ref().expect("durable origin");
        assert_eq!(provenance.origin, "entry");
        assert_eq!(provenance.selected, Some(false));
        assert_eq!(provenance.selection.as_deref(), Some("explicit"));
        let rendered = render_activation(&answer);
        assert!(rendered.contains("entry 'b' was not selected (explicit)"));

        let join = recorded
            .activations
            .iter()
            .find(|activation| activation.summon().as_str() == "consume")
            .expect("the downstream AND-join is visited")
            .activation_id();
        let joined = explain_activation(&recorded, &join.to_string()).unwrap();
        assert_eq!(joined.state, "no_attempt_authorized");
        let edges = &joined.provenance.as_ref().unwrap().incoming_edges;
        assert_eq!(edges.len(), 4);
        assert!(
            edges
                .iter()
                .any(|edge| edge.producer == "b" && !edge.activated)
        );
        let rendered = render_activation(&joined);
        assert!(rendered.contains("incoming AND-join edges"));
        assert!(rendered.contains("b (summon) via Activation"));
        assert!(rendered.contains("did not satisfy the join"));
    }

    #[test]
    fn activation_provenance_names_the_decision_that_admitted_a_successful_join() {
        const JOIN: &str = concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"join\"\nentries = [\"fork\"]\n\n",
            "[ritual.summon.fork]\ncommand = [\"true\"]\n",
            "route = [{ when = \"otherwise\", to = [\"left\", \"right\"] }]\n\n",
            "[ritual.summon.left]\ncommand = [\"true\"]\nafter = [\"fork\"]\n\n",
            "[ritual.summon.right]\ncommand = [\"true\"]\nafter = [\"fork\"]\n\n",
            "[ritual.summon.merge]\ncommand = [\"true\"]\nafter = [\"left\", \"right\"]\n",
        );
        let (root, ritual) = project(JOIN);
        assert!(awaken(root.path(), &ritual, &[]));
        let recorded = reopen(root.path());
        let activation = activation_for(&recorded, "merge");

        let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
        let decision = recorded
            .join_decisions
            .iter()
            .find(|decision| {
                matches!(
                    decision.outcome(),
                    giwri_engine::JoinDecisionOutcome::Eligible { activation: joined }
                        if *joined == activation
                )
            })
            .expect("the successful fan-in is admitted by a durable JoinDecision");
        let expected_decision = decision.id().to_string();
        assert_eq!(
            answer
                .provenance
                .as_ref()
                .and_then(|provenance| provenance.join_decision.as_deref()),
            Some(expected_decision.as_str())
        );
        assert!(
            answer
                .provenance
                .as_ref()
                .and_then(|provenance| provenance.join_decision.as_ref())
                .is_some(),
            "the successful fan-in is admitted by a durable JoinDecision"
        );
    }

    #[test]
    fn activation_provenance_refuses_missing_links() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));

        let mut missing_continuation = reopen(root.path());
        let root_id = activation_for(&missing_continuation, "build");
        missing_continuation.continuations.clear();
        let error = explain_activation(&missing_continuation, &root_id.to_string()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Activation names no continuation")
        );

        let mut missing_instance = reopen(root.path());
        let root_id = activation_for(&missing_instance, "build");
        missing_instance.graph_instances.clear();
        let error = explain_activation(&missing_instance, &root_id.to_string()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("continuation names no GraphInstance")
        );

        let mut missing_predecessor = reopen(root.path());
        let predecessor = activation_for(&missing_predecessor, "build");
        let consumer = activation_for(&missing_predecessor, "report");
        missing_predecessor
            .activations
            .retain(|activation| activation.activation_id() != predecessor);
        let error = explain_activation(&missing_predecessor, &consumer.to_string()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("incoming edge names no predecessor Activation")
        );
    }

    #[test]
    fn activation_obligation_explanation_refuses_missing_obligation_and_route_decision() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let mut recorded = reopen(root.path());
        let missing_obligation = RecordId::generate(RecordKind::EdgeObligation);
        let error = why_activation_obligation(&recorded, missing_obligation).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Activation names no EdgeObligation")
        );

        let continuation = recorded
            .continuations
            .first()
            .expect("the run admitted a root continuation")
            .clone();
        let missing_decision = RecordId::generate(RecordKind::RouteDecision);
        let obligation = EdgeObligationRecord::new(
            missing_obligation,
            &continuation,
            giwri_engine::EdgeObligationOrigin::RouteDecision {
                decision: missing_decision,
            },
            Some(giwri_grammar::Name::new("build").unwrap()),
            giwri_grammar::Name::new("report").unwrap(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        recorded.edge_obligations.push(obligation);
        let error = why_activation_obligation(&recorded, missing_obligation).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("EdgeObligation names no RouteDecision")
        );
    }

    #[test]
    fn activation_provenance_retains_gather_edges_without_summon_ancestry() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let mut gather_origin = reopen(root.path());
        let consumer = activation_for(&gather_origin, "report");
        let row = gather_origin
            .activations
            .iter_mut()
            .find(|activation| activation.activation_id() == consumer)
            .unwrap();
        *row = activation_with_origin(
            row,
            &giwri_domain::CanonicalJson::object_of_distinct_members(vec![
                (
                    "edges".to_owned(),
                    giwri_domain::CanonicalJson::array([
                        giwri_domain::CanonicalJson::object_of_distinct_members(vec![
                            (
                                "activated".to_owned(),
                                giwri_domain::CanonicalJson::boolean(false),
                            ),
                            (
                                "producer".to_owned(),
                                giwri_domain::CanonicalJson::string("results"),
                            ),
                            (
                                "producer_kind".to_owned(),
                                giwri_domain::CanonicalJson::string("gather"),
                            ),
                        ]),
                    ]),
                ),
                (
                    "kind".to_owned(),
                    giwri_domain::CanonicalJson::string("incoming_edges"),
                ),
            ]),
        );
        let answer = explain_activation(&gather_origin, &consumer.to_string()).unwrap();
        let edge = &answer.provenance.as_ref().unwrap().incoming_edges[0];
        assert_eq!(edge.producer_kind, "gather");
        assert_eq!(edge.source_activation, None);
        assert!(!edge.activated);
        let rendered = render_activation(&answer);
        assert!(rendered.contains("results (gather) via no predecessor Activation"));
        assert!(rendered.contains("did not satisfy the join"));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "this renderer contract pins both empty and skipped execution states, including their machine-readable and human-readable forms, in one end-to-end fixture"
    )]
    fn graph_instance_renderer_explains_empty_and_skipped_execution_states() {
        fn answer(activations: Vec<WhyGraphInstanceActivation>) -> WhyGraphInstance {
            WhyGraphInstance {
                graph_instance: "graph".to_owned(),
                continuation: "continuation".to_owned(),
                started_at_utc_ms: 1_724_700_000_000,
                clock_quality: "synchronized".to_owned(),
                executor_profile: "linux-namespaces".to_owned(),
                giwri_version: "0.1.0".to_owned(),
                project: "project".to_owned(),
                admission_capture: "capture".to_owned(),
                admission_tree: "tree".to_owned(),
                admission_capture_observed_at_utc_ms: Some(1_724_700_000_002),
                admission_capture_clock_quality: Some("unknown".to_owned()),
                definition_text: WhyPinnedContent {
                    identity: "definition".to_owned(),
                    content: "source".to_owned(),
                },
                normalized_ritual: Some("ritual".to_owned()),
                normalized_fault_overlay: None,
                normalized_run_metadata: None,
                elaborated_graph: Some("graph".to_owned()),
                effective_configuration: WhyPinnedContent {
                    identity: "configuration".to_owned(),
                    content: "{}".to_owned(),
                },
                invocation_arguments: Vec::new(),
                source: WhyGraphInstanceSource {
                    kind: "external_local_path".to_owned(),
                    path: "/outside/ritual.toml".to_owned(),
                    captured_kind: None,
                    captured_value: None,
                    matches_loaded_text: None,
                },
                ritual_revision: None,
                continuations: Vec::new(),
                branches: Vec::new(),
                activations,
            }
        }

        let empty = render_graph_instance(&answer(Vec::new()));
        assert!(empty.contains("no Activation visits were recorded"));
        assert!(empty.contains("external_local_path path '/outside/ritual.toml'"));

        let mut with_arguments = answer(Vec::new());
        with_arguments.invocation_arguments = vec![WhyInvocationArgument {
            name: "region".to_owned(),
            json: "\"west\"".to_owned(),
            origin: "default".to_owned(),
        }];
        assert!(
            render_graph_instance(&with_arguments)
                .contains("invocation argument region (default) = \"west\"")
        );

        let skipped_entry = WhyGraphInstanceActivation {
            continuation: "continuation".to_owned(),
            activation: "entry-activation".to_owned(),
            summon: "unused".to_owned(),
            state: "no_attempt_authorized".to_owned(),
            observed_at_utc_ms: Some(1_724_700_000_001),
            clock_quality: Some("unknown".to_owned()),
            provenance: WhyActivationProvenance {
                graph_instance: "graph".to_owned(),
                continuation: "continuation".to_owned(),
                summon: "unused".to_owned(),
                origin: "entry".to_owned(),
                selected: Some(false),
                selection: None,
                incoming_edges: Vec::new(),
                obligations: Vec::new(),
                join_decision: None,
                loop_visit: None,
                exhaustions: Vec::new(),
                admission: None,
            },
        };
        let skipped_join = WhyGraphInstanceActivation {
            continuation: "continuation".to_owned(),
            activation: "join-activation".to_owned(),
            summon: "report".to_owned(),
            state: "no_attempt_authorized".to_owned(),
            observed_at_utc_ms: None,
            clock_quality: None,
            provenance: WhyActivationProvenance {
                graph_instance: "graph".to_owned(),
                continuation: "continuation".to_owned(),
                summon: "report".to_owned(),
                origin: "incoming_edges".to_owned(),
                selected: None,
                selection: None,
                incoming_edges: vec![WhyActivationEdge {
                    producer: "unused".to_owned(),
                    producer_kind: "summon".to_owned(),
                    source_activation: None,
                    activated: false,
                }],
                obligations: Vec::new(),
                join_decision: None,
                loop_visit: None,
                exhaustions: Vec::new(),
                admission: None,
            },
        };
        let rendered = render_graph_instance(&answer(vec![skipped_entry, skipped_join]));
        assert!(rendered.contains("entry root: not selected (unknown selection rule)"));
        assert!(rendered.contains("did not satisfy the AND-join"));
        assert!(
            rendered
                .contains("observed at 1724700000001 ms UTC (unknown; advisory, not causal order)")
        );

        let mut siblings = answer(Vec::new());
        siblings.continuations = vec![
            WhyGraphInstanceContinuation {
                continuation: "root".to_owned(),
                max_in_flight: Some(2),
                observed_at_utc_ms: Some(1_724_700_000_002),
                clock_quality: Some("unknown".to_owned()),
                parent: None,
                frontier: None,
            },
            WhyGraphInstanceContinuation {
                continuation: "left".to_owned(),
                max_in_flight: None,
                observed_at_utc_ms: None,
                clock_quality: None,
                parent: Some("root".to_owned()),
                frontier: Some(vec!["activation:root".to_owned()]),
            },
            WhyGraphInstanceContinuation {
                continuation: "right".to_owned(),
                max_in_flight: None,
                observed_at_utc_ms: None,
                clock_quality: None,
                parent: Some("root".to_owned()),
                frontier: Some(vec!["activation:root".to_owned()]),
            },
        ];
        let rendered = render_graph_instance(&siblings);
        assert!(
            rendered
                .contains("observed at 1724700000002 ms UTC (unknown; advisory, not causal order)")
        );
        assert!(rendered.contains("worker cap: 2 Awakening(s) in flight"));
        siblings.branches = vec![
            WhyGraphInstanceBranch {
                leaf: "left".to_owned(),
                lineage: vec!["root".to_owned(), "left".to_owned()],
                segments: vec![
                    WhyContinuationSegment {
                        continuation: "root".to_owned(),
                        records: vec!["activation:root".to_owned()],
                        activations: vec!["activation:root".to_owned()],
                        wakings: Vec::new(),
                    },
                    WhyContinuationSegment {
                        continuation: "left".to_owned(),
                        records: vec!["waking:left".to_owned()],
                        activations: Vec::new(),
                        wakings: vec!["waking:left".to_owned()],
                    },
                ],
                activations: Vec::new(),
            },
            WhyGraphInstanceBranch {
                leaf: "right".to_owned(),
                lineage: vec!["root".to_owned(), "right".to_owned()],
                segments: vec![
                    WhyContinuationSegment {
                        continuation: "root".to_owned(),
                        records: vec!["activation:root".to_owned()],
                        activations: vec!["activation:root".to_owned()],
                        wakings: Vec::new(),
                    },
                    WhyContinuationSegment {
                        continuation: "right".to_owned(),
                        records: vec!["waking:right".to_owned()],
                        activations: Vec::new(),
                        wakings: vec!["waking:right".to_owned()],
                    },
                ],
                activations: Vec::new(),
            },
        ];
        let rendered = render_graph_instance(&siblings);
        assert!(rendered.contains("left is a child of root"));
        assert!(rendered.contains("right is a child of root"));
        assert!(rendered.contains("branch leaf left through [root -> left]"));
        assert!(rendered.contains("branch leaf right through [root -> right]"));
        assert!(rendered.contains("Wakings: waking:left"));
        assert!(rendered.contains("Wakings: waking:right"));
        assert!(!rendered.contains("root -> left -> right"));
    }

    #[test]
    fn every_recorded_question_locates_its_own_rejections() {
        for (question, location) in [
            (RecordedQuestion::Waking, "why.waking"),
            (RecordedQuestion::Activation, "why.activation"),
            (RecordedQuestion::InputConflict, "why.input-conflict"),
            (
                RecordedQuestion::RuntimeResolution,
                "why.runtime-resolution",
            ),
            (RecordedQuestion::GraphInstance, "why.graph-instance"),
        ] {
            assert_eq!(question.location(), location);
            assert_ne!(format!("{question:?}"), "");
        }

        // Four questions, four locations: a rejection never reports the
        // wrong one.
        let locations = [
            RecordedQuestion::Waking.location(),
            RecordedQuestion::Activation.location(),
            RecordedQuestion::InputConflict.location(),
            RecordedQuestion::RuntimeResolution.location(),
            RecordedQuestion::GraphInstance.location(),
        ];
        let distinct: std::collections::BTreeSet<&str> = locations.into_iter().collect();
        assert_eq!(distinct.len(), locations.len());
    }

    #[test]
    fn graph_instance_question_locates_malformed_unknown_and_wrong_family_ids() {
        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let recorded = reopen(root.path());

        let malformed = explain_graph_instance(&recorded, "not-a-record").unwrap_err();
        assert_eq!(malformed.location(), "why.graph-instance");
        assert_eq!(
            crate::error_code::code(&malformed),
            "malformed_graph_instance_id"
        );

        let unknown = RecordId::generate(RecordKind::GraphInstance).to_string();
        let unknown = explain_graph_instance(&recorded, &unknown).unwrap_err();
        assert_eq!(crate::error_code::code(&unknown), "unknown_graph_instance");

        let capture = recorded.captures[0].id().to_string();
        let wrong_family = explain_graph_instance(&recorded, &capture).unwrap_err();
        assert_eq!(
            crate::error_code::code(&wrong_family),
            "record_kind_mismatch"
        );
        assert!(wrong_family.to_string().contains("capture family"));
    }

    /// `why boundary` explains one engine-side crossing from the crossing's own
    /// recorded fact — the observation for a Capture, the attempt for a
    /// Publish — with the boundary Activation as the cause and no Waking
    /// anywhere, because none exists.
    #[test]
    fn why_boundary_explains_both_directions_from_their_own_records() {
        let (root, ritual) = project(CROSSINGS);
        fs::create_dir(root.path().join("incoming")).unwrap();
        fs::write(root.path().join("incoming/note.txt"), b"note\n").unwrap();
        assert!(awaken(root.path(), &ritual, &[]), "both crossings resolve");

        let recorded = reopen(root.path());
        let observed = activation_on(&recorded, "boundary_resolved");
        let capture = explain_boundary(&recorded, &observed.to_string()).unwrap();
        assert_eq!(capture.kind, "capture");
        assert_eq!(capture.state, "boundary_resolved");
        assert_eq!(capture.outcome, "observed");
        assert!(!capture.ambiguous);
        assert_eq!(capture.guidance, None);
        assert_eq!(capture.transition.created, [] as [std::string::String; 0]);
        assert!(capture.authority.executor.is_some());
        assert_eq!(capture.authority.principal, "unknown");
        assert_timestamp_json(
            &serde_json::to_value(&capture).unwrap()["authority"],
            "observed_at_utc_ms",
            "clock_quality",
        );
        let rendered = render_boundary(&capture);
        assert_timestamp_rendering(&rendered, &["boundary record authority"]);
        assert!(
            rendered.contains("no Waking: the engine performed this crossing itself"),
            "{rendered}"
        );
        assert!(!rendered.contains("ambiguous:"), "{rendered}");

        let published = recorded
            .attempts
            .iter()
            .find_map(|attempt| boundary_cause(attempt.authority()))
            .expect("the Publish recorded its cause")
            .1;
        let publish = explain_boundary(&recorded, &published.to_string()).unwrap();
        assert_eq!(publish.kind, "publish");
        assert_eq!(publish.outcome, "created");
        assert_ne!(publish.transition.created, [] as [std::string::String; 0]);
        assert!(!publish.ambiguous);
        assert_eq!(publish.guidance, None);
        assert_eq!(
            publish.state, "terminal_without_value",
            "a Publish produces no value slot, so its resolved row carries none"
        );
        let rendered = render_boundary(&publish);
        assert_timestamp_json(
            &serde_json::to_value(&publish).unwrap()["authority"],
            "observed_at_utc_ms",
            "clock_quality",
        );
        assert_timestamp_rendering(&rendered, &["boundary record authority"]);
        assert!(rendered.contains("created"), "{rendered}");
        assert!(rendered.contains("performed by executor"), "{rendered}");

        // The whole answer serializes, and the run() surface renders it.
        let json = serde_json::to_string(&publish).unwrap();
        assert!(json.contains("\"kind\":\"publish\""), "{json}");
        assert!(
            crate::why_execution_command::run(
                true,
                root.path(),
                RecordedQuestion::Boundary,
                &published.to_string(),
            )
            .unwrap()
            .contains("publish")
        );
    }

    /// A failed Capture records no `CaptureRecord`, so everything an operator
    /// can be told about it after a restart comes from the `BoundaryFailure`
    /// beside its disposition: which crossing, aimed at which authored source,
    /// refused how, under whose authority.
    #[test]
    fn why_boundary_explains_a_restarted_failed_capture_from_its_recorded_detail() {
        let (root, ritual) = project(CROSSINGS);
        assert!(
            !awaken(root.path(), &ritual, &[]),
            "the absent Capture source fails"
        );

        let recorded = reopen(root.path());
        let activation = activation_on(&recorded, "terminal_without_value");
        let answer = explain_boundary(&recorded, &activation.to_string())
            .expect("the recorded failure detail answers");
        assert_eq!(answer.kind, "capture");
        assert_eq!(answer.outcome, "execution_failed");
        assert_eq!(answer.state, "terminal_without_value");
        assert_eq!(answer.location, "incoming/");
        assert_eq!(answer.value, "none");
        assert!(answer.terminal_observed_at_utc_ms.is_some());
        assert_eq!(answer.terminal_clock_quality.as_deref(), Some("unknown"));
        assert_eq!(answer.transition.created, [] as [std::string::String; 0]);
        assert!(!answer.ambiguous);
        assert_eq!(answer.guidance, None);
        assert_eq!(answer.authority.principal, "unknown");
        assert!(
            answer.authority.executor.is_some(),
            "an engine-executed crossing names the executor that performed it"
        );
        assert_ne!(answer.authority.continuation, "not recorded");
        assert_timestamp_json(
            &serde_json::to_value(&answer).unwrap()["authority"],
            "observed_at_utc_ms",
            "clock_quality",
        );
        let statement = &answer.statement;
        assert!(
            statement.starts_with("the boundary capture of incoming/ did not complete:"),
            "{statement}"
        );
        let rendered = render_boundary(&answer);
        assert!(rendered.contains("at incoming/"), "{rendered}");
        assert!(
            rendered.contains("terminal disposition observed at "),
            "{rendered}"
        );
        assert!(
            rendered.contains("advisory, not causal order"),
            "{rendered}"
        );
        assert!(
            rendered.contains("boundary record authority observed at "),
            "{rendered}"
        );
        assert!(rendered.contains("performed by executor"), "{rendered}");
        assert!(
            !rendered.contains("durable failure detail is not recorded"),
            "{rendered}"
        );

        // The identity the answer names is the failure record itself, and it
        // decodes back to exactly the facts the answer stated.
        let detail = recorded
            .boundary_failures
            .iter()
            .find(|failure| failure.activation() == activation)
            .expect("the dispatcher recorded the detail");
        assert_eq!(detail.id().to_string(), answer.record);
        assert_eq!(detail.crossing(), giwri_engine::BoundaryCrossing::Capture);
        assert_eq!(detail.established(), &[] as &[std::path::PathBuf]);
        assert_ne!(detail.refusal(), "");
        let machine = serde_json::to_value(&answer).unwrap();
        assert!(machine["terminal_observed_at_utc_ms"].is_number());
        assert_eq!(machine["terminal_clock_quality"], "unknown");
    }

    /// A Publish refused at an occupied destination did not resolve, so it
    /// records its detail too — established nothing, and says so.
    #[test]
    fn a_refused_publish_records_its_failure_detail_beside_its_disposition() {
        let (root, ritual) = project(CROSSINGS);
        fs::create_dir(root.path().join("incoming")).unwrap();
        fs::write(root.path().join("incoming/note.txt"), b"note\n").unwrap();
        fs::create_dir(root.path().join("released")).unwrap();
        fs::write(root.path().join("released/note.txt"), b"other\n").unwrap();
        assert!(
            !awaken(root.path(), &ritual, &[]),
            "the occupied destination refuses the Publish"
        );

        let recorded = reopen(root.path());
        let detail = recorded
            .boundary_failures
            .iter()
            .find(|failure| failure.crossing() == giwri_engine::BoundaryCrossing::Publish)
            .expect("the refused Publish recorded its detail");
        assert_eq!(detail.location(), "released/");
        assert!(
            detail.established().is_empty(),
            "a collision is established before anything is written"
        );
        let refusal = detail.refusal();
        assert!(refusal.contains("collision"), "{refusal}");
        assert!(
            recorded
                .terminals
                .iter()
                .any(|terminal| terminal.activation() == detail.activation()),
            "the disposition that governs the frontier is recorded beside it"
        );
    }

    /// An ambiguous Publish is the one crossing whose failure can have
    /// established something. Whatever it established is the
    /// `docs/boundary-summon-semantics.md` §6 progress facts an operator routes
    /// diagnosis on, so the record keeps exactly the attempt's list — neither a
    /// summary of it nor a second walk's idea of it.
    #[test]
    fn an_ambiguous_publish_records_exactly_the_paths_it_established() {
        use std::os::unix::fs::PermissionsExt as _;

        let (root, ritual) = project(&CROSSINGS.replace("released/", "released/inner/"));
        fs::create_dir(root.path().join("incoming")).unwrap();
        fs::write(root.path().join("incoming/note.txt"), b"note\n").unwrap();
        let sealed = root.path().join("released");
        fs::create_dir(&sealed).unwrap();
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).unwrap();
        assert!(
            !awaken(root.path(), &ritual, &[]),
            "the Publish did not resolve"
        );
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).unwrap();

        let recorded = reopen(root.path());
        let detail = recorded
            .boundary_failures
            .iter()
            .find(|failure| failure.crossing() == giwri_engine::BoundaryCrossing::Publish)
            .expect("the ambiguous Publish recorded its detail");
        assert_eq!(detail.location(), "released/inner/");
        let refusal = detail.refusal();
        assert!(refusal.contains("partial"), "{refusal}");

        let attempt = recorded
            .attempts
            .iter()
            .find(|attempt| {
                boundary_cause(attempt.authority())
                    .is_some_and(|(_, named)| named == detail.activation())
            })
            .expect("an ambiguous Publish records its attempt");
        assert_eq!(
            detail.established(),
            attempt.outcome().created(),
            "the detail keeps exactly the progress facts the attempt established"
        );
    }

    /// The full answer for an ambiguous crossing with no `PublishAttempt`
    /// behind it: the established paths and the do-not-replay guidance both
    /// come out of the recorded detail.
    #[test]
    fn a_recorded_ambiguous_detail_renders_its_established_paths_and_guidance() {
        let (root, _) = project(CROSSINGS);
        let activation = ActivationId::generate();
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation,
            giwri_grammar::Disposition::PublishAmbiguous,
        );
        let detail = giwri_engine::BoundaryFailure::new(
            RecordId::generate(RecordKind::BoundaryFailure),
            activation,
            giwri_engine::BoundaryCrossing::Publish,
            "released/",
            "partial after 1 path(s): the parent refused the entry",
            vec![std::path::PathBuf::from("/p/released")],
            crate::provenance::boundary_authority(
                giwri_domain::ExecutionContinuationId::generate(),
                activation,
                giwri_domain::ExecutorInstanceId::generate(),
                giwri_domain::ProjectId::generate(),
            ),
        );
        giwri_engine::record_boundary_terminal(
            content.as_ref(),
            &registry,
            Some(&detail),
            &terminal,
        )
        .expect("the pair becomes durable");
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());
        let answer = explain_boundary(&recorded, &activation.to_string())
            .expect("the recorded failure detail answers");
        assert_eq!(answer.kind, "publish");
        assert_eq!(answer.outcome, "publish_ambiguous");
        assert_eq!(answer.transition.created, vec!["/p/released".to_owned()]);
        assert!(answer.ambiguous);
        let guidance = answer.guidance.as_ref().expect("an ambiguous crossing");
        assert!(guidance.contains("no automatic replay"), "{guidance}");
        let rendered = render_boundary(&answer);
        assert!(rendered.contains("created 1 path(s):"), "{rendered}");
        assert!(rendered.contains("/p/released"), "{rendered}");
        assert!(rendered.contains("ambiguous:"), "{rendered}");
    }

    /// A history recorded before the `BoundaryFailure` family existed holds
    /// only the terminal disposition. It must still answer — truthfully, and
    /// without confusing that Waking-free failure with an Activation that was
    /// never a boundary crossing — rather than claiming detail it does not have.
    #[test]
    fn why_boundary_truthfully_explains_a_failed_publish_recorded_without_detail() {
        let (root, _) = project(CROSSINGS);
        let activation = ActivationId::generate();
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation,
            giwri_grammar::Disposition::ExecutionFailed,
        );
        giwri_engine::record_boundary_terminal(content.as_ref(), &registry, None, &terminal)
            .expect("a failed Publish records its terminal-only boundary fact");
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());
        assert_eq!(
            recorded.attempts_at(activation),
            [] as [&giwri_engine::Waking; 0]
        );
        assert_eq!(recorded.attempts, [] as [giwri_engine::PublishAttempt; 0]);
        let answer = explain_boundary(&recorded, &activation.to_string())
            .expect("the terminal-only boundary failure answers truthfully");
        assert_eq!(answer.kind, "boundary");
        assert_eq!(answer.outcome, "execution_failed");
        assert_eq!(answer.state, "terminal_without_value");
        assert!(
            answer
                .statement
                .contains("failed boundary capture/publish Activation")
        );
        assert!(
            answer
                .statement
                .contains("durable failure detail is not recorded")
        );
        assert!(render_boundary(&answer).contains("execution_failed"));
    }

    /// An ambiguous Publish carries the one thing an operator cannot infer:
    /// that the destination moved and that nothing may replay it.
    #[test]
    fn why_boundary_guides_an_operator_through_an_ambiguous_destination() {
        use std::os::unix::fs::PermissionsExt as _;

        let (root, ritual) = project(&CROSSINGS.replace("released/", "released/inner/"));
        fs::create_dir(root.path().join("incoming")).unwrap();
        fs::write(root.path().join("incoming/note.txt"), b"note\n").unwrap();
        let sealed = root.path().join("released");
        fs::create_dir(&sealed).unwrap();
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).unwrap();
        assert!(
            !awaken(root.path(), &ritual, &[]),
            "the Publish did not resolve"
        );
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).unwrap();

        let recorded = reopen(root.path());
        let published = recorded
            .attempts
            .iter()
            .find_map(|attempt| boundary_cause(attempt.authority()))
            .expect("the Publish recorded its cause")
            .1;
        let answer = explain_boundary(&recorded, &published.to_string()).unwrap();
        assert_eq!(answer.outcome, "partial");
        assert!(answer.ambiguous);
        let guidance = answer.guidance.as_ref().expect("an ambiguous crossing");
        assert!(guidance.contains("never a second"), "{guidance}");
        assert!(guidance.contains("no automatic replay"), "{guidance}");
        assert!(render_boundary(&answer).contains("ambiguous:"));
    }

    /// A crossing with no executor recorded says so rather than rendering an
    /// empty field. An engine-executed boundary Activation always names one,
    /// so this is the rendering of a record that named none — a standalone
    /// operation's shape reaching a reader that asked about a crossing.
    /// A destructive crossing's explanation carries the whole transition, on
    /// both surfaces.
    ///
    /// `why boundary` is what an operator reaches for when a force or a merge
    /// has to be understood or undone, so an answer naming only what was
    /// created — no replacement, no removal, no residue, no conflict, no
    /// displaced node still standing aside, and no recoverable pre-state —
    /// would omit precisely what they came for. Both the machine envelope and
    /// the human rendering are asserted, because an operator meets one or the
    /// other and never both.
    #[test]
    fn why_boundary_states_every_transition_fact_on_both_surfaces() {
        let transition = PublishTransition {
            created: vec!["/p/out/new".to_owned()],
            replaced: vec!["/p/out/old".to_owned()],
            removed: vec!["/p/out/gone".to_owned()],
            residue: vec!["/p/out/.giwri-publish.1.0.displaced.x".to_owned()],
            conflicts: vec!["/p/out/both: both moved".to_owned()],
            displaced: vec!["/p/out/held".to_owned()],
            unresolved: vec!["/p/out/other: a file is there".to_owned()],
            preserved_pre_state: Some("tree:blake3:aa".to_owned()),
            merged_result: Some("tree:blake3:bb".to_owned()),
        };
        assert!(!transition.is_silent());
        let answer = WhyBoundary {
            activation: "an-activation".to_owned(),
            kind: "publish".to_owned(),
            record: "publish:an-id".to_owned(),
            state: "boundary_resolved".to_owned(),
            outcome: "applied".to_owned(),
            terminal_observed_at_utc_ms: None,
            terminal_clock_quality: None,
            location: "/p/out".to_owned(),
            value: "tree:blake3:cc".to_owned(),
            transition: transition.clone(),
            ambiguous: false,
            guidance: None,
            authority: WhyAuthority {
                continuation: "a-continuation".to_owned(),
                principal: "unknown".to_owned(),
                selection_source: "unknown".to_owned(),
                assurance: "asserted".to_owned(),
                observed_at_utc_ms: None,
                clock_quality: None,
                executor: None,
            },
            statement: "the Activation published tree:blake3:cc to /p/out".to_owned(),
        };

        let rendered = render_boundary(&answer);
        for needle in [
            "created 1 path(s):",
            "/p/out/new",
            "replaced 1 path(s):",
            "/p/out/old",
            "removed 1 path(s):",
            "/p/out/gone",
            "left as residue 1 path(s):",
            "could not settle 1 path(s):",
            "/p/out/both: both moved",
            "displaced and still standing aside 1 path(s):",
            "/p/out/held",
            "could not be established beyond the first disagreement 1 path(s):",
            "/p/out/other: a file is there",
            "the prior destination state is preserved as tree:blake3:aa",
            "the three-way resolution produced tree:blake3:bb",
        ] {
            assert!(
                rendered.contains(needle),
                "{needle} is missing:\n{rendered}"
            );
        }

        let value = serde_json::to_value(&answer).expect("serializes");
        assert_eq!(value["transition"]["removed"][0], "/p/out/gone");
        assert_eq!(value["transition"]["displaced"][0], "/p/out/held");
        assert_eq!(value["transition"]["merged_result"], "tree:blake3:bb");

        // And a crossing that states none of it says nothing at all rather
        // than a page of empty members.
        let observed = WhyBoundary {
            kind: "capture".to_owned(),
            transition: PublishTransition::default(),
            ..answer
        };
        assert!(PublishTransition::default().is_silent());
        assert!(
            serde_json::to_value(&observed)
                .expect("serializes")
                .get("transition")
                .is_none()
        );
    }

    #[test]
    fn a_crossing_with_no_executor_renders_its_absence() {
        let rendered = render_boundary(&WhyBoundary {
            activation: "an-activation".to_owned(),
            kind: "capture".to_owned(),
            record: "capture:an-id".to_owned(),
            state: "boundary_resolved".to_owned(),
            outcome: "observed".to_owned(),
            terminal_observed_at_utc_ms: None,
            terminal_clock_quality: None,
            location: "/p/incoming".to_owned(),
            value: "tree-1".to_owned(),
            transition: PublishTransition::default(),
            ambiguous: false,
            guidance: None,
            authority: WhyAuthority {
                continuation: "a-continuation".to_owned(),
                principal: "unknown".to_owned(),
                selection_source: "unknown".to_owned(),
                assurance: "asserted".to_owned(),
                observed_at_utc_ms: None,
                clock_quality: None,
                executor: None,
            },
            statement: "the Activation observed /p/incoming".to_owned(),
        });
        assert!(
            rendered.contains("no executor was recorded for it"),
            "{rendered}"
        );
        assert!(!rendered.contains("created"), "{rendered}");
    }

    /// An Activation that crossed no boundary is refused with the row its
    /// recorded facts actually put it on, rather than answered emptily.
    /// A repository-backed project reads back through the same decoders: the
    /// recorded observation's Git provenance survives the reopen.
    ///
    /// What "provenance" is on this host is asked of the observer itself rather
    /// than assumed: a Git too old to honour an attribute source is refused
    /// provenance by design, and a runner shipping one is a host this test
    /// must still pass on. The reopened record is held to agree with a fresh
    /// observation either way, which is the round-trip this test is about.
    #[test]
    fn a_repository_backed_project_reopens_with_its_provenance() {
        let (root, ritual) = project(LINEAR);
        let initialized = std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .status()
            .expect("git runs");
        assert!(initialized.success(), "the fixture repository initializes");
        assert!(awaken(root.path(), &ritual, &[]), "the Ritual resolves");

        let recorded = reopen(root.path());
        let observable = giwri_engine::observe_git(root.path()).is_some();
        assert_eq!(
            recorded
                .captures
                .iter()
                .any(|record| record.git().is_some()),
            observable,
            "the admission observation carries exactly the provenance this host's Git offers"
        );
    }

    /// Only the two dispositions the boundary dispatcher mints without a
    /// Waking may claim a terminal-only boundary answer.
    #[test]
    fn only_the_waking_free_dispositions_read_as_boundary_failures() {
        let mut claimed: Vec<_> = giwri_grammar::Disposition::ALL
            .into_iter()
            .filter(|disposition| super::boundary_failure_disposition(*disposition))
            .map(giwri_grammar::Disposition::key)
            .collect();
        claimed.sort_unstable();
        assert_eq!(claimed, ["execution_failed", "publish_ambiguous"]);
    }

    /// The ambiguous half of the terminal-only vocabulary reads back the same
    /// way: a detail-less history from before the family existed still answers
    /// as the crossing it was, and still says what it cannot prove.
    #[test]
    fn why_boundary_truthfully_explains_an_ambiguous_publish_recorded_without_detail() {
        let (root, _) = project(CROSSINGS);
        let activation = ActivationId::generate();
        let objects = LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation,
            giwri_grammar::Disposition::PublishAmbiguous,
        );
        giwri_engine::record_boundary_terminal(content.as_ref(), &registry, None, &terminal)
            .expect("an ambiguous Publish records its terminal-only boundary fact");
        drop(registry);
        drop(content);

        let recorded = reopen(root.path());
        let answer = explain_boundary(&recorded, &activation.to_string())
            .expect("the terminal-only ambiguity answers truthfully");
        assert_eq!(answer.outcome, "publish_ambiguous");
        assert!(
            answer
                .statement
                .contains("durable failure detail is not recorded")
        );
        assert!(answer.ambiguous);
        let guidance = answer
            .guidance
            .as_ref()
            .expect("an ambiguous terminal-only answer still guides the operator");
        assert_eq!(guidance, AMBIGUITY_GUIDANCE);
    }

    #[test]
    fn why_boundary_refuses_an_activation_that_crossed_nothing() {
        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let resolved = activation_on(&recorded, "resolved");

        let refused = explain_boundary(&recorded, &resolved.to_string()).unwrap_err();
        assert_eq!(refused.location(), "why.boundary");
        assert_eq!(crate::error_code::code(&refused), "activation_not_boundary");
        assert!(
            refused.to_string().contains("no boundary crossing"),
            "{refused}"
        );

        // And a Waking's own explanation still never reads a Publish record.
        let answer =
            explain_waking(&recorded, &waking_of(&recorded, "report").to_string()).unwrap();
        assert!(!render_waking(&answer).to_lowercase().contains("publish"));
    }

    /// Every stream fact is explained in the engine's own words, so a reader is
    /// never left inferring what a missing head or an absent tail meant.
    #[test]
    fn every_recorded_stream_says_what_it_means() {
        use giwri_engine::{CaptureRetention, StreamFact};

        let digest = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::FileContent,
            b"what it said",
        );
        let fact = |mode, retained, head, tail: Option<giwri_domain::ContentDigest>| {
            StreamFact::new(mode, true, tail.is_some(), retained, 128, head, tail)
        };

        let value = stream_of(&fact(CaptureRetention::Semantic, 12, Some(digest), None));
        assert_eq!(value.mode, "semantic");
        assert_eq!(value.retained_bytes, 12);
        assert_eq!(value.head.as_deref(), Some(digest.to_string().as_str()));
        assert!(value.statement.contains("12 bytes are the value"));

        let empty = stream_of(&fact(CaptureRetention::Semantic, 0, Some(digest), None));
        assert!(
            empty.statement.contains("said nothing"),
            "an empty capture is the empty value of its kind, not a contract failure: {}",
            empty.statement
        );

        let failed = stream_of(&fact(CaptureRetention::Semantic, 0, None, None));
        assert!(
            failed.statement.contains("exact or failed"),
            "{}",
            failed.statement
        );

        let fragment = stream_of(&fact(CaptureRetention::Diagnostic, 24, Some(digest), None));
        assert!(fragment.statement.contains("failure evidence"));
        assert!(!fragment.statement.contains("between them"));

        let windowed = stream_of(&fact(
            CaptureRetention::Diagnostic,
            24,
            Some(digest),
            Some(digest),
        ));
        assert!(
            windowed.statement.contains("between them is gone"),
            "the discontinuity is stated rather than left to be noticed: {}",
            windowed.statement
        );
        assert!(windowed.truncated);

        let dropped = stream_of(&fact(CaptureRetention::Diagnostic, 0, None, None));
        assert!(dropped.statement.contains("nothing was kept"));

        let discarded = stream_of(&fact(CaptureRetention::Discard, 0, None, None));
        assert!(
            discarded
                .statement
                .contains("drained under the same discipline"),
            "a discarded stream is still drained, which is what makes the policy a \
             retention decision: {}",
            discarded.statement
        );
    }

    /// A recorded fragment renders both of its streams, and the record it came
    /// from, so an operator can go and read what survived.
    #[test]
    fn a_recorded_fragment_renders_both_of_its_streams() {
        use giwri_engine::{CaptureRetention, StdioFacts, StdioFragment, StreamFact};

        let digest = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::FileContent,
            b"what it said",
        );
        let id = RecordId::generate(RecordKind::StdioFragment);
        let fragment = StdioFragment::new(
            id,
            WakingId::generate(),
            &StdioFacts::new(
                StreamFact::new(CaptureRetention::Discard, false, false, 0, 0, None, None),
                StreamFact::new(
                    CaptureRetention::Diagnostic,
                    false,
                    false,
                    12,
                    131_072,
                    Some(digest),
                    None,
                ),
            ),
        );

        let rendered = fragment_of(&fragment);
        // Through the machine surface as well as the value: `--json` is how an
        // operator's tooling reads this, and a shape that only serializes is
        // half a surface.
        let json = serde_json::to_string(&rendered).expect("it serializes");
        assert_eq!(
            serde_json::from_str::<WhyFragment>(&json).expect("and reads back"),
            rendered
        );
        assert_eq!(rendered.record, id.to_string());
        assert_eq!(
            rendered.stderr.head.as_deref(),
            Some(digest.to_string().as_str())
        );
        assert!(!rendered.stderr.complete, "a fragment never claims an end");
        assert_eq!(rendered.stdout.mode, "discard");
    }

    /// Why there is no fragment is *said*, from the capture modes the Waking
    /// itself recorded, because "nothing survived" and "nothing was ever
    /// captured" are different facts a reader cannot tell apart from a missing
    /// member.
    #[test]
    fn an_absent_fragment_says_why_it_is_absent() {
        use giwri_engine::EnvelopeSummary;

        let scratch = tempfile::tempdir().expect("a scratch directory");
        let ritual = scratch.path().join("ci.giwri");
        std::fs::write(&ritual, LINEAR).expect("the fixture is written");
        let loaded = crate::document_loading::load(&ritual).expect("it loads");
        let name = giwri_grammar::Name::new("build").expect("a canonical name");
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name.clone(),
            loaded
                .graph
                .ritual()
                .summons
                .get(&name)
                .expect("the Summon"),
            loaded.graph.runtime(&name).expect("its Runtime"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new(Vec::new()),
        );

        let of = |envelope: EnvelopeSummary| {
            no_fragment(&Waking::new(
                RecordId::generate(RecordKind::Waking),
                WakingId::generate(),
                &plan,
                ReuseOutcome::Miss,
                None,
                &giwri_engine::ObtainedRuntimeReference::new(
                    RecordId::generate(RecordKind::RuntimeResolutionResult),
                    &giwri_engine::EffectiveEnvironment::default(),
                ),
                envelope,
                SandboxKind::Unsandboxed,
                ExecutorInstanceId::generate(),
                ObservationTimestamp::new(0, ClockQuality::Unknown),
            ))
        };
        let bare = EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::sandboxed(DEFAULT_CEILING),
        );

        let unclaimed = of(bare.clone());
        assert!(unclaimed.contains("died with the engine"), "{unclaimed}");
        assert!(unclaimed.contains("ordinary case"), "{unclaimed}");

        let claimed = of(EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::resolved(
                DEFAULT_CEILING,
                Some(4_096),
                None,
                SandboxKind::LinuxNamespaces,
            ),
        ));
        assert!(
            claimed.contains("a declared slot would have claimed"),
            "a Waking whose slot claimed a stream lost a value as well as a diagnosis: {claimed}"
        );
    }

    /// A stream's mode and the ceiling it was enforced under are one fact
    /// from one source. The pairing is decided once, in `giwri-engine`, where
    /// `WakingEnvelope::stdout()` is
    /// `StreamEnvelope::of_ceiling(ceilings.stdout_bytes())`; the CLI reads
    /// that decision rather than making a second one. So the rendered line
    /// cannot say `captured` with no ceiling to state, nor attach a ceiling to
    /// an `uncaptured` stream: both halves come from the one `Option<u64>`.
    #[test]
    fn a_streams_mode_and_its_ceiling_come_from_the_one_ceiling() {
        assert_eq!(
            render_stream_envelope("stdout", &stream_envelope_of(None), None),
            "    stdout: uncaptured, claimed by no declared slot",
            "no ceiling is a stream no declared slot claimed"
        );
        assert_eq!(
            render_stream_envelope("stderr", &stream_envelope_of(Some(4_096)), Some(4_096)),
            "    stderr: captured under a 4096-byte ceiling",
            "a ceiling is a claimed stream, and it is the ceiling the line states"
        );
    }

    /// The plain-text answer accounts for the payload's own streams: what the
    /// envelope let each of them be, and what became of each of them. An
    /// operator reading `why waking` is not sent to `--json` to learn what
    /// happened to a stream a slot claimed.
    #[test]
    fn the_rendered_waking_says_what_became_of_each_stream() {
        use giwri_engine::{CaptureRetention, StreamFact};

        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let recorded = reopen(root.path());
        let mut answer =
            explain_waking(&recorded, &waking_of(&recorded, "report").to_string()).unwrap();

        let digest = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::FileContent,
            b"what it said",
        );
        answer.envelope.ceilings.stdout_bytes = Some(4_096);
        answer.envelope.ceilings.stderr_bytes = None;
        answer.envelope.stdout = stream_envelope_of(answer.envelope.ceilings.stdout_bytes);
        answer.envelope.stderr = stream_envelope_of(answer.envelope.ceilings.stderr_bytes);
        let result = answer.result.as_mut().expect("a reported attempt");
        result.stdout = stream_of(&StreamFact::new(
            CaptureRetention::Semantic,
            true,
            false,
            12,
            4096,
            Some(digest),
            None,
        ));
        result.stderr = stream_of(&StreamFact::new(
            CaptureRetention::Diagnostic,
            false,
            true,
            24,
            131_072,
            Some(digest),
            Some(digest),
        ));

        let rendered = render_waking(&answer);
        assert!(
            rendered.contains("    stdout: captured under a 4096-byte ceiling"),
            "the envelope says what the payload could observe: {rendered}"
        );
        assert!(
            rendered.contains("    stderr: uncaptured"),
            "and says so of the stream no slot claimed: {rendered}"
        );
        assert!(
            rendered.contains("    stdout: a declared slot claimed this stream, and its 12 bytes"),
            "the result says what became of the claimed stream: {rendered}"
        );
        assert!(
            rendered.contains(&format!("      head {digest}")),
            "and where to go and read it: {rendered}"
        );
        assert!(
            rendered.contains("    stderr: "),
            "both streams are accounted for: {rendered}"
        );
        assert!(
            rendered.contains(&format!("      tail {digest}")),
            "including a windowed fragment's kept end: {rendered}"
        );
    }

    /// An ambiguous attempt's plain-text answer says what its streams left
    /// behind, or says in words why nothing did — never leaves the reader with
    /// an absence to interpret.
    #[test]
    fn the_rendered_ambiguity_says_what_its_streams_left_behind() {
        use giwri_engine::{CaptureRetention, StdioFacts, StdioFragment, StreamFact};

        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let ambiguous = record_further_waking(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
        );
        let recorded = reopen(root.path());
        let mut answer = explain_waking(&recorded, &ambiguous.to_string()).unwrap();

        let absent = render_waking(&answer);
        assert!(
            absent.contains("died with the engine"),
            "why there is no fragment is said, not left as a missing line: {absent}"
        );

        let digest = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::FileContent,
            b"what it managed to say",
        );
        let record = RecordId::generate(RecordKind::StdioFragment);
        let fragment = fragment_of(&StdioFragment::new(
            record,
            ambiguous,
            &StdioFacts::new(
                StreamFact::new(CaptureRetention::Discard, false, false, 0, 0, None, None),
                StreamFact::new(
                    CaptureRetention::Diagnostic,
                    false,
                    false,
                    22,
                    131_072,
                    Some(digest),
                    None,
                ),
            ),
        ));
        let ambiguity = answer.ambiguity.as_mut().expect("an unreported attempt");
        ambiguity.no_fragment = None;
        ambiguity.fragment = Some(fragment);

        let rendered = render_waking(&answer);
        assert!(
            rendered.contains(&format!("    fragment {record}")),
            "the record the surviving bytes are named by: {rendered}"
        );
        assert!(
            rendered.contains("decides nothing"),
            "a fragment is diagnostic only, and the line says so: {rendered}"
        );
        assert!(
            rendered.contains("      stderr: "),
            "and both of its streams are rendered: {rendered}"
        );
        assert!(
            rendered.contains(&format!("        head {digest}")),
            "with the identity of what survived: {rendered}"
        );
        assert!(
            !rendered.contains("died with the engine"),
            "there is a fragment, so nothing explains an absence: {rendered}"
        );
    }

    /// A fragment recorded beside an ambiguous Waking is rendered beside it,
    /// and changes nothing about the ambiguity: the same replay decision, the
    /// same absent result.
    #[test]
    fn a_fragment_recorded_for_an_ambiguous_attempt_is_rendered_beside_it() {
        use giwri_engine::{CaptureRetention, StdioFacts, StdioFragment, StreamFact};

        let (root, ritual) = project(LINEAR);
        assert!(
            awaken(root.path(), &ritual, &[]),
            "a linear Ritual resolves"
        );
        let ambiguous = record_further_waking(
            root.path(),
            &ritual,
            "build",
            ActivationId::generate(),
            AttemptCoordinates::first(),
        );

        // The bytes its readers had, preserved and then named by a fragment of
        // this Waking — exactly what the executor writes from `finish`'s error
        // paths. The handles are dropped before the project is reopened,
        // because the registry handle is exclusive.
        let (record, said) = {
            let objects = LocalObjectStore::create(root.path()).unwrap();
            let content = Arc::new(ContentStore::new(objects));
            let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
            let said = content
                .preserve(
                    giwri_domain::DigestDomain::FileContent,
                    b"what it managed to say",
                )
                .expect("the bytes are preserved");
            let fragment = StdioFragment::new(
                RecordId::generate(RecordKind::StdioFragment),
                ambiguous,
                &StdioFacts::new(
                    StreamFact::new(CaptureRetention::Discard, false, false, 0, 0, None, None),
                    StreamFact::new(
                        CaptureRetention::Diagnostic,
                        false,
                        false,
                        22,
                        131_072,
                        Some(said.digest()),
                        None,
                    ),
                ),
            );
            giwri_engine::record_stdio_fragment(content.as_ref(), &registry, &fragment)
                .expect("the fragment becomes authoritative");
            (fragment.id(), said.digest())
        };

        let recorded = reopen(root.path());
        let answer = explain_waking(&recorded, &ambiguous.to_string()).unwrap();
        let ambiguity = answer.ambiguity.as_ref().expect("an unreported attempt");

        let rendered = ambiguity.fragment.as_ref().expect("the fragment is found");
        assert_eq!(rendered.record, record.to_string());
        assert!(rendered.observed_at_utc_ms.is_some());
        assert_eq!(rendered.clock_quality.as_deref(), Some("unknown"));
        assert_eq!(
            rendered.stderr.head.as_deref(),
            Some(said.to_string().as_str())
        );
        assert!(rendered.stderr.statement.contains("failure evidence"));
        assert!(
            ambiguity.no_fragment.is_none(),
            "there is one, so nothing explains its absence"
        );

        assert!(answer.result.is_none(), "the ambiguity is untouched");
        assert!(ambiguity.replays, "and so is the replay decision");

        let human = render_waking(&answer);
        assert!(human.contains("stdio fragment observed at "), "{human}");
        assert!(human.contains("advisory, not causal order"), "{human}");

        let json = serde_json::to_string(&answer).unwrap();
        let machine: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(machine["ambiguity"]["fragment"]["observed_at_utc_ms"].is_number());
        assert_eq!(machine["ambiguity"]["fragment"]["clock_quality"], "unknown");
        assert_eq!(serde_json::from_str::<WhyWaking>(&json).unwrap(), answer);
    }
}
