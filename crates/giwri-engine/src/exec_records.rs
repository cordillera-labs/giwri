//! The three execution record families, and the two moments they become
//! authoritative.
//!
//! `docs/crash-and-power-loss-durability-contract.md` §5 and §6 give this
//! module exactly two shapes, and they are not the same shape:
//!
//! ```text
//! construct Waking record          process terminates
//! Preserve Waking record body              |
//! RecordRegistry finalize Waking   harvest eligible immutable values
//!         |                                |
//!         v                        Preserve outputs/evidence durably
//! user code may be spawned                 |
//!                                  Preserve canonical terminal record bodies
//!                                          |
//!                                          v
//!                                  WakingResult + (ActivationResolution
//!                                                 | terminal disposition)
//!                                  finalize atomically
//! ```
//!
//! [`record_waking`] is the first. It admits one identity, alone, and returning
//! from it is the *only* thing that authorizes user code — which is why it
//! takes no sandbox, no view, and no command: nothing it can be handed could
//! let it start a process, so the ordering cannot be violated by rearranging
//! this module.
//!
//! [`record_terminal`] is the second. It admits the `WakingResult` and, when
//! that attempt determines the Activation's fate, the corresponding
//! `ActivationResolution` or terminal disposition, in one transaction. When the
//! attempt does not determine it — a retryable failure — the `WakingResult`
//! records **alone**, and the Activation is left unresolved on purpose:
//!
//! > A retryable failure records its `WakingResult` while leaving the
//! > Activation unresolved.
//!
//! # Preserve before Record, structurally
//!
//! Every body is preserved before any identity is admitted, and every value a
//! body references is preserved before the body is. That is not a convention
//! here: [`giwri_store::RecordTransaction::admit`] accepts a `Preserved` token
//! and nothing else, so the one invalid recovered state — authority naming
//! content the store cannot provide — has no moment at which it could be
//! created.
//!
//! # What the terminal records may and may not say
//!
//! A `WakingResult` is the terminal fact of one *attempt*. An
//! `ActivationResolution` is the semantic fate of the *Activation*. Collapsing
//! them would make "resolved" a property of a process rather than of a
//! workflow, and [`TerminalGroupError`] refuses every pairing in which they
//! would disagree — a resolution beside a failed attempt, a disposition of
//! `resolved`, a fate naming a different Activation, a resolution based on a
//! different Waking.

use crate::activation::{ActivationPlan, AttemptCoordinates, ReuseOutcome};
use crate::execution_view::{ExecutionView, leaf_content};
use crate::harvest::{CandidateChange, HarvestError, harvest_candidates};
use crate::input_conflict::TerminalDisposition;
use crate::process_environment::{EffectiveEnvironment, EnvironmentVariableSource};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, body_with_schema, decode_timestamp, member, parsed,
    record_identity, timestamp_value,
};
use crate::resource_ceilings::EffectiveResourceCeilings;
use crate::reuse_decision::ReuseDecision;
use crate::reuse_key::ReuseKey;
use crate::secret_resolution::SecretDeliveryProvenance;
use crate::slot_observation::{SlotCandidate, SlotFailure, SlotObservation};
use crate::terminal::{AttemptOutcome, DetailCode, TerminalClassification};
use giwri_domain::CanonicalJson;
use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, ExecutionContinuationId, ExecutorInstanceId,
    ObservationDuration, ObservationTimestamp, RecordId, RecordKind, TreeEntryKind, WakingId,
};
use giwri_grammar::{AmbiguousRetry, BindingKind, Disposition, Name, ReusePolicy, ViewPath};
use giwri_sandbox::{NetworkAuthority, SandboxKind};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
};
use std::collections::BTreeMap;
use std::fmt;
use std::io;

/// One scope of the process-visible view, as the envelope states it.
///
/// `docs/storage-and-execution-view-semantics.md` §14 requires the semantic
/// envelope to describe the resolved view — content identities, target paths,
/// visibility, mutability, fresh-versus-inherited origin — and to describe
/// **none** of the physical mechanism. No host path appears here for that
/// reason: changing where the engine materialized a value must not perturb
/// reuse identity, and a host path in the envelope would make it do exactly
/// that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeScope {
    path: ViewPath,
    kind: BindingKind,
}

impl EnvelopeScope {
    /// The scope `kind` grants at `path`.
    #[must_use]
    pub const fn new(path: ViewPath, kind: BindingKind) -> Self {
        Self { path, kind }
    }

    #[must_use]
    pub const fn path(&self) -> &ViewPath {
        &self.path
    }

    #[must_use]
    pub const fn kind(&self) -> BindingKind {
        self.kind
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string(self.kind.keyword())),
            member("path", CanonicalJson::string(self.path.as_node())),
        ])
    }

    fn decode(value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item("scope", value, |reader| {
            Ok(Self {
                kind: reader.named("kind", BindingKind::of_keyword)?,
                path: reader.named("path", |path| ViewPath::new(path).ok())?,
            })
        })
    }
}

/// What one of a payload's streams was, as the process could observe it.
///
/// One fact and no others, because the envelope is the *process-visible*
/// execution contract and the exact-reuse key
/// (`docs/storage-and-execution-view-semantics.md` §14): whether a declared
/// slot claimed the stream, which decides whether the payload's output became a
/// value or was merely read. The effective byte ceiling a claimed stream was
/// enforced under is *not* stated here — it is one dimension of
/// [`crate::EffectiveResourceCeilings`], stated once, so two conforming
/// encoders of one contract cannot disagree. Which retention policy governed an
/// unclaimed stream is not something the payload could observe and is
/// deliberately absent too; it lives on the Waking's result, beside the
/// evidence it governs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamEnvelope {
    /// A declared slot claims this stream.
    Captured,
    /// No declared slot claims this stream.
    #[default]
    Uncaptured,
}

impl StreamEnvelope {
    /// The recorded keyword this is written as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Captured => "captured",
            Self::Uncaptured => "uncaptured",
        }
    }

    /// What a resolved capture ceiling says about the stream it belongs to.
    ///
    /// Derived rather than stored: the ceilings already say whether a slot
    /// claimed each stream, and a mode kept beside them could contradict them.
    #[must_use]
    pub const fn of_ceiling(limit_bytes: Option<u64>) -> Self {
        match limit_bytes {
            Some(_) => Self::Captured,
            None => Self::Uncaptured,
        }
    }

    fn to_canonical_value(self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![member(
            "mode",
            CanonicalJson::string(self.keyword()),
        )])
    }

    fn decode(reader: &BodyReader<'_>, key: &'static str) -> Result<Self, RecordDecodeError> {
        reader.object(key, |stream| {
            let mode = stream.text("mode")?;
            match mode {
                "captured" => Ok(Self::Captured),
                "uncaptured" => Ok(Self::Uncaptured),
                _ => Err(RecordDecodeError::Malformed(format!(
                    "'{mode}' is not a recorded stream envelope"
                ))),
            }
        })
    }
}

/// The effective execution envelope one Waking ran under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeSummary {
    scopes: Vec<EnvelopeScope>,
    network: NetworkAuthority,
    ceilings: EffectiveResourceCeilings,
}

impl EnvelopeSummary {
    /// The envelope granting `scopes`, bounded by `ceilings`, reaching
    /// `network`.
    ///
    /// [`Self::of_view`] is how an executor builds one, because the scopes an
    /// attempt actually got are the assembled view's. This states the same
    /// value directly, for a caller that already has the resolved contract and
    /// no view to read it off.
    #[must_use]
    pub const fn new(
        scopes: Vec<EnvelopeScope>,
        network: NetworkAuthority,
        ceilings: EffectiveResourceCeilings,
    ) -> Self {
        Self {
            scopes,
            network,
            ceilings,
        }
    }

    /// The envelope of `view`, bounded by `ceilings` and reaching `network`.
    #[must_use]
    pub fn of_view(
        view: &ExecutionView,
        network: NetworkAuthority,
        ceilings: EffectiveResourceCeilings,
    ) -> Self {
        Self {
            scopes: view
                .scopes()
                .iter()
                .map(|scope| EnvelopeScope::new(scope.view_path().clone(), scope.kind()))
                .collect(),
            network,
            ceilings,
        }
    }

    /// Every scope the process could see, in the order the view resolved them.
    #[must_use]
    pub fn scopes(&self) -> &[EnvelopeScope] {
        &self.scopes
    }

    #[must_use]
    pub const fn network(&self) -> NetworkAuthority {
        self.network
    }

    /// Every resource ceiling this attempt was authorized and enforced under.
    ///
    /// One member holding one value: the wall clock, the two stream capture
    /// ceilings, core-file bytes and the scratch footprint are one
    /// sub-component of this envelope
    /// (`docs/waking-resource-ceiling-semantics.md` §1, §10), not facts
    /// scattered across it.
    #[must_use]
    pub const fn ceilings(&self) -> &EffectiveResourceCeilings {
        &self.ceilings
    }

    /// What the payload's standard output was, as the payload could observe it.
    #[must_use]
    pub const fn stdout(&self) -> StreamEnvelope {
        StreamEnvelope::of_ceiling(self.ceilings.stdout_bytes())
    }

    /// What the payload's standard error was, as the payload could observe it.
    #[must_use]
    pub const fn stderr(&self) -> StreamEnvelope {
        StreamEnvelope::of_ceiling(self.ceilings.stderr_bytes())
    }

    /// The canonical value of this envelope.
    ///
    /// `pub(crate)` because the exact-reuse key is computed over the *same*
    /// envelope value the Waking records, through this one encoder rather than
    /// through a second spelling of it: two encodings of one contract could
    /// drift, and a key that drifted from the record would answer a question
    /// about a program nobody ran.
    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("ceilings", self.ceilings.to_canonical_value()),
            member("network", CanonicalJson::string(self.network.keyword())),
            member(
                "scope",
                CanonicalJson::array(self.scopes.iter().map(EnvelopeScope::to_canonical_value)),
            ),
            member("stderr", self.stderr().to_canonical_value()),
            member("stdout", self.stdout().to_canonical_value()),
        ])
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let ceilings = EffectiveResourceCeilings::decode(reader)?;
        let summary = Self {
            scopes: reader
                .array("scope")?
                .iter()
                .map(EnvelopeScope::decode)
                .collect::<Result<Vec<_>, _>>()?,
            network: reader.named("network", NetworkAuthority::from_keyword)?,
            ceilings,
        };
        // The stream members are derived from the ceilings, so a body whose
        // two spellings disagree is a body no conforming encoder produced.
        // Reading it would silently pick one of two contracts.
        for (key, stated, derived) in [
            (
                "stdout",
                StreamEnvelope::decode(reader, "stdout")?,
                summary.stdout(),
            ),
            (
                "stderr",
                StreamEnvelope::decode(reader, "stderr")?,
                summary.stderr(),
            ),
        ] {
            if stated != derived {
                return Err(RecordDecodeError::Malformed(format!(
                    "{key} is recorded {} while its ceiling says {}",
                    stated.keyword(),
                    derived.keyword()
                )));
            }
        }
        Ok(summary)
    }
}

/// A millisecond count as a canonical number.
///
/// A count too large for a JCS number to state exactly saturates rather than
/// refusing: a record that could not say how long an attempt took would be
/// worse than one stating a ceiling no real attempt reaches. The bound itself
/// belongs to the encoder, not here — a little under three hundred thousand
/// years in milliseconds.
fn milliseconds(count: u128) -> CanonicalJson {
    CanonicalJson::saturating_integer(i128::try_from(count).unwrap_or(i128::MAX))
}

/// A byte count as a canonical number, saturating for the same reason
/// [`milliseconds`] does: a record that could not state a ceiling would be
/// worse than one stating a bound no real capture reaches.
fn count(bytes: u64) -> CanonicalJson {
    CanonicalJson::saturating_integer(i128::from(bytes))
}

/// A millisecond count from an already-measured interval.
fn elapsed_millis(elapsed: ObservationDuration) -> CanonicalJson {
    milliseconds(u128::from(elapsed.elapsed_ms()))
}

/// The durable authorization of one physical execution attempt.
///
/// Recording this record *is* the launch-authorization boundary; there is no
/// separate `LaunchAuthorized` event, and adding one would be adding a second
/// answer to a question this record already answers.
///
/// # The Runtime realization this attempt actually received
///
/// `docs/runtime-environment-and-secret-semantics.md` §9.1 requires the body to
/// name "the successful `RuntimeResolutionResult` whose local realization it
/// used", and [`Self::new`] takes that identity rather than an option: a Waking
/// that could not name one cannot be constructed, which is how "no Waking
/// without a successful, locally available realization" becomes a property of
/// the type instead of a check somebody has to remember.
///
/// The consequences §9.1 states precisely are exactly the ones that hold here:
/// the canonical body bytes change, the body's content digest changes with
/// them, pinned fixtures are re-pinned — and the Waking's own historical
/// observation identity stays `UUIDv7` and does not become content-derived.
///
/// There is deliberately no graph-instance-wide binding. Two Wakings of one
/// `GraphInstance` may name different results, because that is what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waking {
    id: RecordId,
    /// Named `attempt` rather than `waking` because the struct already says
    /// which family it belongs to; the recorded member is still `waking`.
    attempt: WakingId,
    activation: ActivationId,
    continuation: ExecutionContinuationId,
    summon: Name,
    resolved_inputs: RecordId,
    runtime_result: RecordId,
    environment: BTreeMap<String, EnvironmentVariableSource>,
    envelope: EnvelopeSummary,
    ambiguous_retry: AmbiguousRetry,
    reuse: ReuseOutcome,
    policy: ReusePolicy,
    reuse_key: Option<ReuseKey>,
    sandbox: SandboxKind,
    effective_uid: u32,
    effective_gid: u32,
    executor: ExecutorInstanceId,
    coordinates: AttemptCoordinates,
    authorized_at: ObservationTimestamp,
}

/// The Waking family's independently owned canonical body layout.
///
/// Version 3 added the two per-stream members of the effective envelope.
/// Version 4 adds the declared reuse `policy` and, for every attempt whose
/// Runtime identity was strong enough to compare, the exact-reuse `key` its
/// execution contract derives. Both are additive in *shape* and still a
/// version bump, because the decoder claims them: a body written before them
/// is refused rather than read as a Waking that happened to declare `never`
/// and compute no key. Refusing it is the truthful answer — this build cannot
/// tell what that Waking's declared policy was, and inventing one would put a
/// fabricated authorial declaration into a value the engine treats as
/// observed, and then let source eligibility filter on it.
///
/// Version 5 states every resource dimension once. The envelope's separate
/// `ceiling_ms` and the per-stream `limit_bytes` are gone; in their place is a
/// single `ceilings` member carrying the whole `EffectiveResourceCeilings` —
/// wall clock, the two stream capture ceilings, core-file bytes, and the
/// writable-scratch footprint — so no ceiling is written in two places and two
/// conforming encoders of one contract cannot disagree about one. What each
/// stream retains is only the process-visible captured/uncaptured fact, which
/// the ceilings already imply, so the decoder claims that agreement too: a body
/// whose recorded stdout or stderr mode contradicts what its ceilings say is
/// refused as malformed rather than resolved in favour of either. Unlike 3 and
/// 4 this is a *narrowing* of the layout, so a pre-bump body is refused rather
/// than migrated, and `REUSE_KEY_LAYOUT` advanced with it because the key
/// digests the envelope wholesale.
pub const WAKING_RECORD_SCHEMA: i32 = 5;

impl Waking {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::Waking;

    /// The authorization of `waking`, planned by `plan`, running `reuse`'s
    /// decision under `sandbox` on `executor`, within `envelope`.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "a Waking is required to carry its identity, its plan's coordinates, the \
                  reuse decision and the key that decision was reached against, the \
                  effective envelope, the isolation it ran under, the executor that \
                  authorized it, and when — grouping them behind a second struct would \
                  only give the same obligation another name"
    )]
    pub fn new(
        id: RecordId,
        waking: WakingId,
        plan: &ActivationPlan,
        reuse: ReuseOutcome,
        reuse_key: Option<ReuseKey>,
        runtime: &ObtainedRuntimeReference,
        envelope: EnvelopeSummary,
        sandbox: SandboxKind,
        executor: ExecutorInstanceId,
        authorized_at: ObservationTimestamp,
    ) -> Self {
        let payload_identity = sandbox.effective_identity();
        Self {
            id,
            attempt: waking,
            activation: plan.activation(),
            continuation: plan.continuation(),
            summon: plan.summon().clone(),
            resolved_inputs: plan.resolved_inputs(),
            runtime_result: runtime.result,
            environment: runtime.environment.clone(),
            envelope,
            ambiguous_retry: plan.ambiguous_retry(),
            reuse,
            // Derived here rather than taken as an argument: the declared
            // policy is a fact of the plan, and a caller allowed to state a
            // different one could record an authorial declaration nobody made.
            policy: plan.reuse(),
            reuse_key,
            sandbox,
            effective_uid: payload_identity.0,
            effective_gid: payload_identity.1,
            executor,
            coordinates: plan.coordinates(),
            authorized_at,
        }
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    #[must_use]
    pub const fn waking(&self) -> WakingId {
        self.attempt
    }

    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    /// The Summon this attempt was an attempt at.
    #[must_use]
    pub const fn summon(&self) -> &Name {
        &self.summon
    }

    /// The exact immutable inputs this attempt executed against, by the
    /// identity of the record that states them.
    #[must_use]
    pub const fn resolved_input_set(&self) -> RecordId {
        self.resolved_inputs
    }

    /// The authoritative successful `RuntimeResolutionResult` whose local
    /// realization this attempt actually ran under (§9.1).
    #[must_use]
    pub const fn runtime_resolution_result(&self) -> RecordId {
        self.runtime_result
    }

    /// Where every variable of the effective process environment came from.
    ///
    /// Values are deliberately absent. §8.3 permits delivery-class provenance
    /// and forbids retaining plaintext environment values that might carry a
    /// credential, and the non-secret values themselves are already durable in
    /// the pinned Runtime definition and the provider's own result — so what
    /// only the live executor knew is which of those two supplied each name,
    /// and that is exactly what this states.
    #[must_use]
    pub const fn environment(&self) -> &BTreeMap<String, EnvironmentVariableSource> {
        &self.environment
    }

    #[must_use]
    pub const fn envelope(&self) -> &EnvelopeSummary {
        &self.envelope
    }

    /// The effective policy governing replay of this attempt if it never
    /// reports.
    #[must_use]
    pub const fn ambiguous_retry(&self) -> AmbiguousRetry {
        self.ambiguous_retry
    }

    /// What reuse planning decided for this attempt.
    ///
    /// Always a miss on a recorded Waking: a hit produces no attempt at all,
    /// and the decoder refuses the other spelling on this family by name.
    #[must_use]
    pub const fn reuse(&self) -> ReuseOutcome {
        self.reuse
    }

    /// The reuse policy the pinned Summon declared for this attempt.
    ///
    /// Recorded rather than re-derived because source eligibility filters on
    /// it: a Summon declaring `never` is the author saying this result is not
    /// a function of its contract, so its Wakings are never substitution
    /// sources — and a definition revised afterwards must not be able to make
    /// them into sources retroactively.
    ///
    /// Distinct from [`Self::reuse`], which is what planning *decided*. A
    /// recorded Waking's decision is always a miss, because a hit produces no
    /// Waking at all.
    #[must_use]
    pub const fn policy(&self) -> ReusePolicy {
        self.policy
    }

    /// The exact-reuse key of the contract this attempt ran under, absent when
    /// the provider could not identify the userspace it realized.
    ///
    /// Recorded on every attempt whose realization identity is strong,
    /// whatever the declared policy: a Summon switched to `exact` later is
    /// then answerable from facts rather than from a recomputation against a
    /// definition and a realization that have both moved on.
    #[must_use]
    pub const fn reuse_key(&self) -> Option<ReuseKey> {
        self.reuse_key
    }

    /// The kind of isolation this attempt actually ran under.
    #[must_use]
    pub const fn sandbox(&self) -> SandboxKind {
        self.sandbox
    }

    #[must_use]
    pub const fn executor(&self) -> ExecutorInstanceId {
        self.executor
    }

    /// Numeric uid the payload was authorized to observe.
    #[must_use]
    pub const fn effective_uid(&self) -> u32 {
        self.effective_uid
    }

    /// Numeric gid the payload was authorized to observe.
    #[must_use]
    pub const fn effective_gid(&self) -> u32 {
        self.effective_gid
    }

    #[must_use]
    pub const fn coordinates(&self) -> AttemptCoordinates {
        self.coordinates
    }

    /// When this attempt was authorized, as the recording executor's wall
    /// clock read it.
    ///
    /// Read by `crate::runtime_cache_reclamation` as the newest evidence that
    /// a provider realization was still being used. It is advisory selection
    /// input inside an explicit operator invocation, never a control input:
    /// nothing about execution, replay, or ordering consults it.
    #[must_use]
    pub const fn authorized_at(&self) -> ObservationTimestamp {
        self.authorized_at
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "activation",
                CanonicalJson::string(self.activation.to_string()),
            ),
            member(
                "ambiguous_retry",
                CanonicalJson::string(self.ambiguous_retry.keyword()),
            ),
            member(
                "attempt_ordinal",
                CanonicalJson::saturating_integer(i128::from(self.coordinates.ordinal())),
            ),
            member("authorized_at", timestamp_value(self.authorized_at)),
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member(
                "environment",
                CanonicalJson::object_of_distinct_members(
                    self.environment
                        .iter()
                        .map(|(name, source)| member(name, CanonicalJson::string(source.keyword())))
                        .collect(),
                ),
            ),
            member("envelope", self.envelope.to_canonical_value()),
            member("executor", CanonicalJson::string(self.executor.to_string())),
            member(
                "effective_gid",
                CanonicalJson::saturating_integer(i128::from(self.effective_gid)),
            ),
            member(
                "effective_uid",
                CanonicalJson::saturating_integer(i128::from(self.effective_uid)),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member(
                "resolved_input_set",
                CanonicalJson::string(self.resolved_inputs.to_string()),
            ),
            member("reuse", CanonicalJson::string(self.reuse.keyword())),
            member("reuse_policy", CanonicalJson::string(self.policy.keyword())),
            member(
                "runtime_resolution_result",
                CanonicalJson::string(self.runtime_result.to_string()),
            ),
            member("sandbox", CanonicalJson::string(self.sandbox.keyword())),
            member("summon", CanonicalJson::string(self.summon.as_str())),
            member("waking", CanonicalJson::string(self.attempt.to_string())),
        ];
        // Absent rather than null: the first attempt at an Activation follows
        // nothing, and an explicit null would be claiming it follows something
        // unnamed.
        if let Some(previous) = self.coordinates.previous() {
            members.push(member(
                "previous_waking",
                CanonicalJson::string(previous.to_string()),
            ));
        }
        // Absent rather than null for the same reason: a weak realization
        // identity yields no key at all, and a null would be claiming a key
        // whose value went unrecorded.
        if let Some(key) = self.reuse_key {
            members.push(member("reuse_key", CanonicalJson::string(key.to_string())));
        }
        body_with_schema(WAKING_RECORD_SCHEMA, members)
    }

    /// The Waking one recorded body states.
    ///
    /// This is the inverse of [`Self::to_canonical_bytes`] and lives beside it
    /// for that reason. Every member a Waking carries is stated exactly — an
    /// identity, a registered keyword, a whole number of milliseconds — so the
    /// round trip is lossless, and restart can read the effective
    /// `ambiguous_retry` **this attempt was authorized under** rather than
    /// recomputing it from a definition that may since have been edited.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record_schema(&body, WAKING_RECORD_SCHEMA, |reader| {
            let ordinal = u32::try_from(reader.count("attempt_ordinal")?).map_err(|_| {
                RecordDecodeError::UnexpectedShape {
                    member: "attempt_ordinal".to_owned(),
                    expected: "an attempt ordinal",
                }
            })?;
            // Absent rather than null is how a first attempt says it follows
            // nothing, so an ordinal past the first with no predecessor is a body
            // that contradicts itself rather than one to interpret generously.
            let coordinates = match (ordinal, reader.optional_text("previous_waking")?) {
                (0, None) => AttemptCoordinates::first(),
                // Ordinal zero is the first attempt and follows nothing; a body
                // that pairs it with a predecessor contradicts itself rather than
                // being interpreted generously.
                (0, Some(_)) => {
                    return Err(RecordDecodeError::UnexpectedShape {
                        member: "attempt_ordinal".to_owned(),
                        expected: "a first attempt (ordinal 0) names no previous_waking",
                    });
                }
                (_, Some(previous)) => AttemptCoordinates::after(
                    ordinal,
                    previous
                        .parse()
                        .map_err(|_| RecordDecodeError::UnreadableValue {
                            member: "previous_waking".to_owned(),
                            value: previous.to_owned(),
                        })?,
                ),
                (_, None) => {
                    return Err(RecordDecodeError::MissingMember(
                        "previous_waking".to_owned(),
                    ));
                }
            };
            Ok(Self {
                id: record_identity(reader, RecordKind::Waking)?,
                attempt: reader.named("waking", |id| id.parse().ok())?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                continuation: reader.named("continuation", |id| id.parse().ok())?,
                summon: reader.named("summon", |value| Name::new(value).ok())?,
                resolved_inputs: reader.named("resolved_input_set", |id| id.parse().ok())?,
                runtime_result: reader.named("runtime_resolution_result", |id| id.parse().ok())?,
                environment: reader.object("environment", decode_environment)?,
                envelope: reader.object("envelope", EnvelopeSummary::decode)?,
                ambiguous_retry: reader.named("ambiguous_retry", AmbiguousRetry::of_keyword)?,
                reuse: recorded_decision(reader)?,
                policy: reader.named("reuse_policy", ReusePolicy::of_keyword)?,
                reuse_key: reader
                    .optional_text("reuse_key")?
                    .map(|value| {
                        ReuseKey::of_recorded(value).ok_or_else(|| {
                            RecordDecodeError::UnreadableValue {
                                member: "reuse_key".to_owned(),
                                value: value.to_owned(),
                            }
                        })
                    })
                    .transpose()?,
                sandbox: reader.named("sandbox", SandboxKind::from_keyword)?,
                effective_uid: u32::try_from(reader.count("effective_uid")?).map_err(|_| {
                    RecordDecodeError::UnexpectedShape {
                        member: "effective_uid".to_owned(),
                        expected: "a uid",
                    }
                })?,
                effective_gid: u32::try_from(reader.count("effective_gid")?).map_err(|_| {
                    RecordDecodeError::UnexpectedShape {
                        member: "effective_gid".to_owned(),
                        expected: "a gid",
                    }
                })?,
                executor: reader.named("executor", |id| id.parse().ok())?,
                coordinates,
                authorized_at: reader.object("authorized_at", decode_timestamp)?,
            })
        })
    }
}

/// Everything a Waking records about the Runtime realization it received.
///
/// It is one value rather than two arguments because the two are one fact: a
/// realization was obtained under a durable authority, and the environment the
/// payload was told was composed from that realization's contribution and the
/// pinned Runtime's authored `env`. Recording either without the other would
/// leave the body able to say what was obtained without saying what it supplied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObtainedRuntimeReference {
    result: RecordId,
    environment: BTreeMap<String, EnvironmentVariableSource>,
}

impl ObtainedRuntimeReference {
    /// The reference to the successful `RuntimeResolutionResult` `result`,
    /// whose realization composed `environment`.
    #[must_use]
    pub fn new(result: RecordId, environment: &EffectiveEnvironment) -> Self {
        Self {
            result,
            environment: environment.provenance(),
        }
    }

    /// The result this Waking will name.
    #[must_use]
    pub const fn result(&self) -> RecordId {
        self.result
    }
}

/// The reuse decision one `Waking` body states, refusing the one spelling a
/// Waking can never truthfully carry.
///
/// [`ReuseOutcome::from_keyword`] accepts `hit`, because the vocabulary is one
/// vocabulary and the [`crate::ReuseDecision`] family writes both spellings.
/// What is refused is `hit` *here*: a substituted Activation runs no process,
/// so a Waking recording one would be an authorization for an attempt that was
/// decided not to happen. It is named as its own refusal rather than folded
/// into "does not name anything", because the value does name something — it
/// names something this family never records.
fn recorded_decision(reader: &BodyReader<'_>) -> Result<ReuseOutcome, RecordDecodeError> {
    let decision = reader.named("reuse", ReuseOutcome::from_keyword)?;
    match decision {
        ReuseOutcome::Miss => Ok(decision),
        ReuseOutcome::Hit => Err(RecordDecodeError::ValueNotRecordedHere {
            member: "reuse".to_owned(),
            value: decision.keyword().to_owned(),
        }),
    }
}

/// The recorded environment provenance one body states.
///
/// The member's names are data — they are whatever the payload's variables were
/// called — so this enumerates rather than asking for names it cannot know, and
/// a source keyword this build does not list is refused rather than guessed at.
fn decode_environment(
    reader: &BodyReader<'_>,
) -> Result<BTreeMap<String, EnvironmentVariableSource>, RecordDecodeError> {
    reader
        .entries()
        .iter()
        .map(|(name, value)| {
            let keyword = value
                .text()
                .ok_or_else(|| RecordDecodeError::UnexpectedShape {
                    member: name.clone(),
                    expected: "a string",
                })?;
            let source = EnvironmentVariableSource::of_keyword(keyword).ok_or_else(|| {
                RecordDecodeError::UnreadableValue {
                    member: name.clone(),
                    value: keyword.to_owned(),
                }
            })?;
            Ok((name.clone(), source))
        })
        .collect()
}

/// How one entry in a persistence-eligible scope differs from the state that
/// scope was initialized with, with its content preserved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarvestedChange {
    /// The entry was not in the initialized base.
    Added {
        /// What kind of entry it is.
        kind: TreeEntryKind,
        /// Its preserved content, absent for a directory.
        value: Option<ContentDigest>,
    },
    /// The entry was in the base and is now something else.
    Modified {
        /// What kind of entry it now is.
        kind: TreeEntryKind,
        /// Its preserved content, absent for a directory.
        value: Option<ContentDigest>,
    },
    /// The entry was in the base and is gone.
    Removed,
}

impl HarvestedChange {
    /// The stable keyword this change is recorded as.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Added { .. } => "added",
            Self::Modified { .. } => "modified",
            Self::Removed => "removed",
        }
    }

    /// The preserved content, when this change has any.
    #[must_use]
    pub const fn value(&self) -> Option<ContentDigest> {
        match self {
            Self::Added { value, .. } | Self::Modified { value, .. } => *value,
            Self::Removed => None,
        }
    }
}

/// One preserved difference a Waking made to a persistence-eligible scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestedValue {
    scope: ViewPath,
    path: ViewPath,
    change: HarvestedChange,
}

impl HarvestedValue {
    #[must_use]
    pub const fn scope(&self) -> &ViewPath {
        &self.scope
    }

    #[must_use]
    pub const fn path(&self) -> &ViewPath {
        &self.path
    }

    #[must_use]
    pub const fn change(&self) -> &HarvestedChange {
        &self.change
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member("change", CanonicalJson::string(self.change.keyword())),
            member("path", CanonicalJson::string(self.path.as_node())),
            member("scope", CanonicalJson::string(self.scope.as_node())),
        ];
        if let HarvestedChange::Added { kind, .. } | HarvestedChange::Modified { kind, .. } =
            &self.change
        {
            members.push(member("kind", CanonicalJson::string(kind.as_str())));
        }
        if let Some(value) = self.change.value() {
            members.push(member("value", CanonicalJson::string(value.to_string())));
        }
        CanonicalJson::object_of_distinct_members(members)
    }
}

impl HarvestedValue {
    /// States that one recorded `harvested` item is a shape this encoder writes.
    ///
    /// The optional members are optional in exactly one direction: `kind` is
    /// written when — and only when — the change added or modified something,
    /// and `value` when that something had preserved content. A body that states
    /// either for a removal is one this encoder never wrote, and reading past it
    /// would be reading a change GIWRI did not record.
    fn validate(value: &CanonicalJson) -> Result<(), RecordDecodeError> {
        BodyReader::item("harvested", value, |item| {
            let removed = item.named("change", |change| match change {
                "added" | "modified" => Some(false),
                "removed" => Some(true),
                _ => None,
            })?;
            for spelled in ["path", "scope"] {
                ViewPath::new(item.text(spelled)?).map_err(|error| {
                    RecordDecodeError::Malformed(format!("harvested {spelled}: {error}"))
                })?;
            }
            let kind = item.optional_text("kind")?;
            let preserved = item.optional_text("value")?;
            if removed {
                return match (kind, preserved) {
                    (None, None) => Ok(()),
                    _ => Err(RecordDecodeError::Malformed(
                        "a removed harvested entry states a kind or a value".to_owned(),
                    )),
                };
            }
            let stated = kind.ok_or_else(|| {
                RecordDecodeError::Malformed(
                    "an added or modified harvested entry states no kind".to_owned(),
                )
            })?;
            if TreeEntryKind::of_str(stated).is_none() {
                return Err(RecordDecodeError::UnreadableValue {
                    member: "kind".to_owned(),
                    value: stated.to_owned(),
                });
            }
            // A directory has no preserved content of its own, so an absent
            // value is an ordinary reading rather than an omission.
            match preserved {
                None => Ok(()),
                Some(digest) => digest.parse::<ContentDigest>().map(|_| ()).map_err(|_| {
                    RecordDecodeError::UnreadableValue {
                        member: "value".to_owned(),
                        value: digest.to_owned(),
                    }
                }),
            }
        })
    }
}

/// Which terminal outcomes retain eligible writable state as evidence.
///
/// `docs/storage-and-execution-view-semantics.md` §13 splits harvesting into
/// *what can be harvested*, settled by binding type, and *which eligible state
/// is retained*, settled by terminal persistence policy. V1's authored surface
/// declares no retention policy, so the second half is this small seam rather
/// than a field nobody can write.
///
/// The default retains for every disposition, and that is not laxity: an
/// `evidence-from` binding routed on `execution_failed` or `contract_failed`
/// has nothing to bind unless the failing attempt's eligible state was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EvidenceRetention {
    /// Retain eligible state whatever the attempt came to.
    #[default]
    Always,
    /// Retain eligible state only from an attempt that satisfied its contract.
    OnlyWhenResolved,
}

impl EvidenceRetention {
    /// Whether an attempt classified `disposition` retains its eligible state.
    #[must_use]
    pub const fn retains(self, disposition: Disposition) -> bool {
        match self {
            Self::Always => true,
            Self::OnlyWhenResolved => matches!(disposition, Disposition::Resolved),
        }
    }

    /// The stable keyword this policy is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::OnlyWhenResolved => "only_when_resolved",
        }
    }

    /// The policy one recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        [Self::Always, Self::OnlyWhenResolved]
            .into_iter()
            .find(|policy| policy.keyword() == value)
    }
}

/// The engine could not harvest, which is never a workflow outcome.
#[derive(Debug)]
pub enum HarvestEvidenceError {
    /// A persistence-eligible scope could not be observed.
    Unobservable(HarvestError),
    /// A harvested entry could not be read.
    Unreadable {
        /// The view path of the entry.
        path: ViewPath,
        /// What the operating system said.
        source: io::Error,
    },
    /// A harvested value could not be preserved.
    Storage(StoreError),
}

impl fmt::Display for HarvestEvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unobservable(error) => {
                write!(f, "eligible state could not be observed: {error}")
            }
            Self::Unreadable { path, source } => {
                write!(f, "{path} could not be read for harvesting: {source}")
            }
            Self::Storage(error) => write!(f, "a harvested value could not be preserved: {error}"),
        }
    }
}

impl std::error::Error for HarvestEvidenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unobservable(error) => Some(error),
            Self::Unreadable { source, .. } => Some(source),
            Self::Storage(error) => Some(error),
        }
    }
}

impl From<StoreError> for HarvestEvidenceError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

impl From<HarvestError> for HarvestEvidenceError {
    fn from(value: HarvestError) -> Self {
        Self::Unobservable(value)
    }
}

/// Preserves every eligible difference this Waking made to its view.
///
/// Eligibility is not decided here and cannot be: `scratch` scopes have no
/// harvest root, a `scratch` subspace nested inside an `edit` or `create` tree
/// is a boundary the observing walk stops at, and `read` scopes are input
/// rather than product. There is no filter to get wrong, because there is
/// nothing ineligible to filter — which is what makes §10's guarantee that
/// scratch is never retained "regardless of Waking outcome or failure-retention
/// policy" hold even under [`EvidenceRetention::Always`].
///
/// # Errors
///
/// Returns [`HarvestEvidenceError`] when a scope cannot be observed, an entry
/// cannot be read, or a value cannot be preserved.
pub fn harvest_evidence<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    view: &ExecutionView,
) -> Result<Vec<HarvestedValue>, HarvestEvidenceError> {
    let mut harvested = Vec::new();
    for candidate in harvest_candidates(view)? {
        let change = match candidate.change() {
            CandidateChange::Removed => HarvestedChange::Removed,
            CandidateChange::Added(entry) | CandidateChange::Modified(entry) => {
                let value = match entry.kind() {
                    TreeEntryKind::Directory => None,
                    _ => Some(preserve_leaf(store, view, candidate.path())?),
                };
                let kind = entry.kind();
                if matches!(candidate.change(), CandidateChange::Added(_)) {
                    HarvestedChange::Added { kind, value }
                } else {
                    HarvestedChange::Modified { kind, value }
                }
            }
        };
        harvested.push(HarvestedValue {
            scope: candidate.scope().clone(),
            path: candidate.path().clone(),
            change,
        });
    }
    Ok(harvested)
}

/// Preserves the content of one non-directory entry, through the same rule
/// observation used to identify it.
fn preserve_leaf<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    view: &ExecutionView,
    path: &ViewPath,
) -> Result<ContentDigest, HarvestEvidenceError> {
    let host = view.host_path(path);
    let unreadable = |source: io::Error| HarvestEvidenceError::Unreadable {
        path: path.clone(),
        source,
    };
    let metadata = std::fs::symlink_metadata(&host).map_err(unreadable)?;
    let (_, bytes) = leaf_content(&host, &metadata).map_err(unreadable)?;
    Ok(store.preserve(DigestDomain::FileContent, &bytes)?.digest())
}

/// What became of the private execution state after the attempt ended.
///
/// Recorded rather than assumed. Scratch and the private view are removed
/// because they are disposable, and a removal that did not happen is a fact an
/// operator needs — a view left behind is disk that will not come back on its
/// own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupOutcome {
    /// Scratch and the private execution state were removed.
    Removed,
    /// They were deliberately kept, for inspection.
    Retained,
    /// Removal was attempted and refused.
    Failed(String),
}

impl CleanupOutcome {
    /// The stable keyword this outcome is recorded as.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::Retained => "retained",
            Self::Failed(_) => "failed",
        }
    }

    /// The two removals of one attempt's private state, as one recorded
    /// outcome.
    ///
    /// A Waking now owns two ephemeral directories — the execution view's, and
    /// the capture transport's — and the record carries one cleanup fact. The
    /// join keeps the *worse* of the two, because "removed" beside a failure
    /// would be a record claiming residue was cleared when some of it was not,
    /// and an operator reading one word needs the word that sends them looking.
    #[must_use]
    pub fn merged(self, other: Self) -> Self {
        match (&self, &other) {
            (Self::Failed(_), _) => self,
            (_, Self::Failed(_)) => other,
            (Self::Retained, _) | (_, Self::Retained) => Self::Retained,
            (Self::Removed, Self::Removed) => Self::Removed,
        }
    }

    /// What refused, when removal was attempted and refused.
    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        match self {
            Self::Failed(detail) => Some(detail),
            Self::Removed | Self::Retained => None,
        }
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![member("outcome", CanonicalJson::string(self.keyword()))];
        if let Self::Failed(detail) = self {
            members.push(member("detail", CanonicalJson::string(detail)));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// The cleanup outcome one recorded object states, the inverse of
    /// [`Self::to_canonical_value`] and beside it.
    ///
    /// Lossless: a refusal's own detail is written, so this is the one
    /// terminal member that can be read back without inventing anything.
    ///
    /// `pub(crate)` rather than private: [`crate::secret_resolution`]'s
    /// recorded secret-delivery provenance embeds a `cleanup` member in this
    /// exact shape and reuses this decoder rather than restating it.
    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let keyword = reader.text("outcome")?;
        // Spelled through `keyword` rather than against literals, so the
        // written and read vocabularies cannot drift apart.
        if let Some(outcome) = [Self::Removed, Self::Retained]
            .into_iter()
            .find(|outcome| outcome.keyword() == keyword)
        {
            return Ok(outcome);
        }
        if keyword == Self::Failed(String::new()).keyword() {
            return Ok(Self::Failed(reader.text("detail")?.to_owned()));
        }
        Err(RecordDecodeError::UnreadableValue {
            member: "outcome".to_owned(),
            value: keyword.to_owned(),
        })
    }
}

impl fmt::Display for CleanupOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(detail) => write!(f, "failed: {detail}"),
            other => f.write_str(other.keyword()),
        }
    }
}

/// What one of a payload's streams was *read for*, and therefore what the
/// engine kept.
///
/// This is the retention disposition, and it lives here rather than on the
/// envelope because it is not something the payload could observe: a stream is
/// drained under the same discipline whichever value is in force, and only
/// what GIWRI writes down differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureRetention {
    /// A declared slot claimed the stream, so the capture is a semantic value.
    Semantic,
    /// Nothing claimed it, and a bounded head and tail were kept as failure
    /// evidence.
    Diagnostic,
    /// Nothing claimed it and nothing was kept.
    Discard,
}

impl CaptureRetention {
    /// Every disposition, in the order the vocabulary is stated.
    pub const ALL: [Self; 3] = [Self::Semantic, Self::Diagnostic, Self::Discard];

    /// The recorded keyword this is written as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Semantic => "semantic",
            Self::Diagnostic => "diagnostic",
            Self::Discard => "discard",
        }
    }

    /// The disposition a recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.keyword() == value)
    }
}

impl fmt::Display for CaptureRetention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// What one stream's reader observed, and what became of it.
///
/// `head` and `tail` are separate content identities rather than one joined
/// value, so that a diagnostic fragment's discontinuity is *structural*:
/// nothing a payload can write makes its own output look continuous across the
/// gap. A semantic capture has a `head` and no `tail`; a successful collection
/// stream names its canonical `CollectionValue` there, while file captures and
/// diagnostic fragments name `FileContent`. A diagnostic fragment has a
/// `tail` only when something was dropped between the two; a resolved Waking's
/// diagnostic streams and every discarded stream have neither.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamFact {
    mode: CaptureRetention,
    complete: bool,
    truncated: bool,
    retained_bytes: u64,
    limit_bytes: u64,
    head: Option<ContentDigest>,
    tail: Option<ContentDigest>,
}

impl StreamFact {
    /// The fact one reader observed, holding `head` and `tail`.
    #[must_use]
    pub const fn new(
        mode: CaptureRetention,
        complete: bool,
        truncated: bool,
        retained_bytes: u64,
        limit_bytes: u64,
        head: Option<ContentDigest>,
        tail: Option<ContentDigest>,
    ) -> Self {
        Self {
            mode,
            complete,
            truncated,
            retained_bytes,
            limit_bytes,
            head,
            tail,
        }
    }

    /// A stream nothing drained, which is every stream of a Waking that never
    /// launched.
    #[must_use]
    pub const fn undrained() -> Self {
        Self::new(CaptureRetention::Discard, false, false, 0, 0, None, None)
    }

    /// What the stream was read for.
    #[must_use]
    pub const fn mode(&self) -> CaptureRetention {
        self.mode
    }

    /// Whether the reader saw the stream reach its own end.
    #[must_use]
    pub const fn complete(&self) -> bool {
        self.complete
    }

    /// Whether more was written than is held.
    #[must_use]
    pub const fn truncated(&self) -> bool {
        self.truncated
    }

    /// How many bytes *this record* holds.
    ///
    /// Zero whenever nothing was kept — a resolved Waking's diagnostic
    /// fragment, a discarded stream, an attempt retaining no evidence — even
    /// where the reader itself saw bytes. It is a fact about the record rather
    /// than about the reader, so that a reader of the record can trust it
    /// against the content identities beside it.
    #[must_use]
    pub const fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }

    /// The effective ceiling this stream was read under: the slot's for a
    /// semantic capture, and the diagnostic window's own sum for a fragment.
    #[must_use]
    pub const fn limit_bytes(&self) -> u64 {
        self.limit_bytes
    }

    /// The capture itself, or a fragment's retained beginning.
    #[must_use]
    pub const fn head(&self) -> Option<ContentDigest> {
        self.head
    }

    /// A fragment's retained end, absent when nothing was dropped.
    #[must_use]
    pub const fn tail(&self) -> Option<ContentDigest> {
        self.tail
    }

    /// Every immutable value this fact references.
    fn referenced_values(&self) -> impl Iterator<Item = ContentDigest> + '_ {
        self.head.into_iter().chain(self.tail)
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member("complete", CanonicalJson::boolean(self.complete)),
            member("limit_bytes", count(self.limit_bytes)),
            member("mode", CanonicalJson::string(self.mode.keyword())),
            member("retained_bytes", count(self.retained_bytes)),
            member("truncated", CanonicalJson::boolean(self.truncated)),
        ];
        if let Some(head) = self.head {
            members.push(member("head", CanonicalJson::string(head.to_string())));
        }
        if let Some(tail) = self.tail {
            members.push(member("tail", CanonicalJson::string(tail.to_string())));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let mode = reader.named("mode", CaptureRetention::of_keyword)?;
        Ok(Self {
            mode,
            complete: reader.boolean("complete")?,
            truncated: reader.boolean("truncated")?,
            retained_bytes: reader.count("retained_bytes")?,
            limit_bytes: reader.count("limit_bytes")?,
            head: optional_stream_digest(reader, "head", mode == CaptureRetention::Semantic)?,
            tail: reader.optional_digest("tail", DigestDomain::FileContent)?,
        })
    }
}

/// A semantic stream can name a file or its canonical collection value; every
/// retained diagnostic fragment is ordinary file content.
fn optional_stream_digest(
    reader: &BodyReader<'_>,
    member: &str,
    collection_allowed: bool,
) -> Result<Option<ContentDigest>, RecordDecodeError> {
    if reader.optional_member(member).is_none() {
        return Ok(None);
    }
    reader
        .named(member, |value| {
            let digest = value.parse::<ContentDigest>().ok()?;
            let allowed = digest.domain() == DigestDomain::FileContent
                || (collection_allowed && digest.domain() == DigestDomain::CollectionValue);
            allowed.then_some(digest)
        })
        .map(Some)
}

/// Both of a payload's streams, as one recorded member.
///
/// Total over the two rather than a map with absent entries: every command
/// Waking has exactly two streams, and a reader asking about one of them
/// should never have to decide what an absent entry meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdioFacts {
    stdout: StreamFact,
    stderr: StreamFact,
}

impl StdioFacts {
    /// The facts of a Waking whose streams were read as `stdout` and `stderr`.
    #[must_use]
    pub const fn new(stdout: StreamFact, stderr: StreamFact) -> Self {
        Self { stdout, stderr }
    }

    /// The facts of a Waking whose streams nothing drained.
    #[must_use]
    pub const fn undrained() -> Self {
        Self::new(StreamFact::undrained(), StreamFact::undrained())
    }

    #[must_use]
    pub const fn stdout(&self) -> &StreamFact {
        &self.stdout
    }

    #[must_use]
    pub const fn stderr(&self) -> &StreamFact {
        &self.stderr
    }

    /// Every immutable value these facts reference.
    fn referenced_values(&self) -> impl Iterator<Item = ContentDigest> + '_ {
        self.stdout
            .referenced_values()
            .chain(self.stderr.referenced_values())
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("stderr", self.stderr.to_canonical_value()),
            member("stdout", self.stdout.to_canonical_value()),
        ])
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            stdout: reader.object("stdout", StreamFact::decode)?,
            stderr: reader.object("stderr", StreamFact::decode)?,
        })
    }
}

/// The authoritative terminal fact of one physical attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakingResult {
    id: RecordId,
    waking: WakingId,
    activation: ActivationId,
    classification: TerminalClassification,
    outcome: AttemptOutcome,
    candidates: Vec<SlotObservation>,
    stdio: StdioFacts,
    retention: EvidenceRetention,
    harvested: Vec<HarvestedValue>,
    cleanup: CleanupOutcome,
    secrets: SecretDeliveryProvenance,
    observed_at: ObservationTimestamp,
    elapsed: ObservationDuration,
}

impl WakingResult {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::WakingResult;

    /// The terminal fact of `waking`, attempting `activation`.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WakingResult is required to carry the terminal outcome, its \
                  classification, per-slot candidates, per-stream facts, retained \
                  evidence, cleanup, and timing; grouping them behind a second struct \
                  would only rename the same obligation"
    )]
    pub const fn new(
        id: RecordId,
        waking: WakingId,
        activation: ActivationId,
        classification: TerminalClassification,
        outcome: AttemptOutcome,
        candidates: Vec<SlotObservation>,
        stdio: StdioFacts,
        retention: EvidenceRetention,
        harvested: Vec<HarvestedValue>,
        cleanup: CleanupOutcome,
        secrets: SecretDeliveryProvenance,
        observed_at: ObservationTimestamp,
        elapsed: ObservationDuration,
    ) -> Self {
        Self {
            id,
            waking,
            activation,
            classification,
            outcome,
            candidates,
            stdio,
            retention,
            harvested,
            cleanup,
            secrets,
            observed_at,
            elapsed,
        }
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    #[must_use]
    pub const fn waking(&self) -> WakingId {
        self.waking
    }

    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    #[must_use]
    pub const fn classification(&self) -> &TerminalClassification {
        &self.classification
    }

    /// What the sandbox reported, kept beside the classification.
    #[must_use]
    pub const fn outcome(&self) -> &AttemptOutcome {
        &self.outcome
    }

    /// Every declared slot's observation, satisfied or not.
    #[must_use]
    pub fn candidates(&self) -> &[SlotObservation] {
        &self.candidates
    }

    /// What became of each of the payload's own streams.
    #[must_use]
    pub const fn stdio(&self) -> &StdioFacts {
        &self.stdio
    }

    /// The eligible state this attempt retained.
    #[must_use]
    pub fn harvested(&self) -> &[HarvestedValue] {
        &self.harvested
    }

    #[must_use]
    pub const fn cleanup(&self) -> &CleanupOutcome {
        &self.cleanup
    }

    /// The non-secret provenance of this attempt's payload secrets: what was
    /// required, how it was delivered, from which class of source, whether it
    /// resolved, and whether the ephemeral delivery state was removed.
    #[must_use]
    pub const fn secrets(&self) -> &SecretDeliveryProvenance {
        &self.secrets
    }

    /// The measured elapsed interval of the physical attempt.
    #[must_use]
    pub const fn elapsed(&self) -> ObservationDuration {
        self.elapsed
    }

    /// Every immutable value this record references, which must all be
    /// preserved before it may become authoritative.
    #[must_use]
    pub fn referenced_values(&self) -> Vec<ContentDigest> {
        let candidates = self
            .candidates
            .iter()
            .filter_map(|observation| observation.candidate().map(SlotCandidate::value));
        let harvested = self
            .harvested
            .iter()
            .filter_map(|value| value.change().value());
        candidates
            .chain(harvested)
            .chain(self.stdio.referenced_values())
            .collect()
    }

    /// States that one recorded body is a whole, well-formed `WakingResult`.
    ///
    /// # Why this exists beside the projections
    ///
    /// [`WakingResultFacts`] and [`WakingResultEvidence`] are *projections*:
    /// they read the members their own caller routes on and, by construction,
    /// do not close the body. That is the right shape for a reader that needs
    /// three fields and has no business refusing a body over a fourth — but it
    /// is the wrong shape for the moment history is first trusted. A projection
    /// asked to be the only check accepts a body with arbitrary extra top-level
    /// members, and accepts a `disposition_detail` whose `terminal_evidence` is
    /// anything at all, because it claims that member only so the nested object
    /// reads completely and never looks at what is in it.
    ///
    /// So this is the full pass, run *before* the projections are believed:
    /// every member [`Self::to_canonical_bytes`] writes is claimed and shaped,
    /// the nested evidence is decoded with the codec that owns it, and the body
    /// is closed — so a member this build has never heard of is a refusal rather
    /// than something quietly rendered around.
    ///
    /// It validates rather than decodes because a `WakingResult` cannot be
    /// honestly reconstructed: [`AttemptOutcome::NeverLaunched`] records the
    /// sandbox's own rendered prose, and turning that back into the refusal it
    /// came from would mean fabricating one. Every member is still checked; what
    /// is not done is inventing a value out of a rendering.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing, is
    /// the wrong shape, names nothing this build admits — an `id` of another
    /// record family included — or is a member this family never wrote.
    pub fn validate_body(bytes: &[u8]) -> Result<(), RecordDecodeError> {
        let parsed_body = parsed(bytes)?;
        BodyReader::of_record(&parsed_body, |reader| {
            record_identity(reader, RecordKind::WakingResult)?;
            reader.named("waking", |id| id.parse::<WakingId>().ok())?;
            reader.named("activation", |id| id.parse::<ActivationId>().ok())?;
            // Claims `disposition` and `disposition_detail` together, and reads
            // the nested evidence against the shape its code registers — the
            // exact pair the projection leaves unpoliced.
            TerminalClassification::decode(reader)?;
            AttemptOutcome::validate("outcome", reader.required_member("outcome")?)?;
            reader.object("candidate", |candidates| {
                candidates
                    .entries()
                    .iter()
                    .map(|(name, value)| RecordedSlot::decode(name, value).map(|_| ()))
                    .collect::<Result<Vec<_>, _>>()
            })?;
            reader.object("stdio", |stdio| StdioFacts::decode(stdio))?;
            reader.named("retention", |keyword| {
                EvidenceRetention::of_keyword(keyword)
            })?;
            for harvested in reader.array("harvested")? {
                HarvestedValue::validate(harvested)?;
            }
            reader.object("cleanup", CleanupOutcome::decode)?;
            reader.object(
                "secret_delivery",
                crate::secret_resolution::RecordedSecretDelivery::decode,
            )?;
            reader.object("observed_at", decode_timestamp)?;
            reader.count("elapsed_ms")?;
            Ok(())
        })
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body(vec![
            member(
                "activation",
                CanonicalJson::string(self.activation.to_string()),
            ),
            member(
                "candidate",
                CanonicalJson::object_of_distinct_members(
                    self.candidates
                        .iter()
                        .map(SlotObservation::to_canonical_member)
                        .collect(),
                ),
            ),
            member("cleanup", self.cleanup.to_canonical_value()),
            member(
                "disposition",
                CanonicalJson::string(self.classification.disposition().key()),
            ),
            member(
                "disposition_detail",
                self.classification.to_canonical_value(),
            ),
            member("elapsed_ms", elapsed_millis(self.elapsed)),
            member(
                "harvested",
                CanonicalJson::array(
                    self.harvested
                        .iter()
                        .map(HarvestedValue::to_canonical_value),
                ),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("observed_at", timestamp_value(self.observed_at)),
            member("outcome", self.outcome.to_canonical_value()),
            member("retention", CanonicalJson::string(self.retention.keyword())),
            member("secret_delivery", self.secrets.to_canonical_value()),
            member("stdio", self.stdio.to_canonical_value()),
            member("waking", CanonicalJson::string(self.waking.to_string())),
        ])
    }
}

/// What one recorded `WakingResult` says about the attempt it belongs to.
///
/// Restart needs three things from a terminal attempt fact: which attempt it
/// is the result of, which Activation that attempt attempted, and which
/// disposition it reached. It gets exactly those, and this type exists rather
/// than a whole-record decoder because a whole-record decoder would have to
/// lie. [`AttemptOutcome::NeverRan`] records what the sandbox *said*, as prose
/// the sandbox wrote; no reader can turn a rendered message back into the
/// [`giwri_sandbox::SandboxError`] it came from, and inventing one would put a
/// fabricated refusal into a value the engine then treats as observed.
///
/// The retained evidence a `WakingResult` also carries — per-slot candidates,
/// harvested values, cleanup, timing — is read by the evidence-binding path
/// that needs it, against the members its own bindings name. The frontier does
/// not route evidence, so it does not read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakingResultFacts {
    id: RecordId,
    waking: WakingId,
    activation: ActivationId,
    disposition: Disposition,
}

impl WakingResultFacts {
    /// The attempt facts one recorded `WakingResult` body states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record_projection(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::WakingResult)?,
                waking: reader.named("waking", |id| id.parse().ok())?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                disposition: reader.named("disposition", Disposition::from_key)?,
            })
        })
    }

    /// The same projection, but only of a body that has first been held to
    /// every member the `WakingResult` family writes.
    ///
    /// [`Self::decode`] is a *projection*: it reads the four members its caller
    /// needs and, being a projection, tolerates a body carrying members it does
    /// not look at. That is right for a reader answering a narrow question and
    /// wrong for a trust boundary. Recovery is a trust boundary: storage
    /// verification establishes that the bytes are the bytes the admission
    /// named, and nothing about whether they are a record *this build* can
    /// read. A body with a malformed outcome, candidate, cleanup,
    /// secret-delivery, timing or terminal-evidence member would project
    /// perfectly and go on to decide whether resumed work may execute.
    ///
    /// So the full pass runs first and the projection runs on a body that
    /// already decoded whole. Stated here, once, rather than at each caller,
    /// because a caller that forgot it would fail open and nothing would say so.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, names nothing this build admits, or is a member this
    /// family never wrote.
    pub fn validated(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        WakingResult::validate_body(bytes)?;
        Self::decode(bytes)
    }

    /// The durable identity of the record these facts came from.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The attempt this is the terminal fact of.
    #[must_use]
    pub const fn waking(&self) -> WakingId {
        self.waking
    }

    /// The Activation that attempt attempted.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The disposition the attempt was classified as.
    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.disposition
    }
}

/// One declared slot exactly as a recorded `WakingResult` states it.
///
/// Deliberately not a [`SlotObservation`]: the recorded body states an
/// unsatisfied slot's *keyword* and nothing else, so reconstructing a
/// [`SlotFailure`] would mean inventing the adapter prose no attempt wrote.
/// A satisfied slot is stated exactly and reads back whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedSlot {
    /// The adapter produced this candidate value.
    Satisfied {
        /// The declared slot.
        slot: Name,
        /// The declared kind its adapter observed it through.
        kind: giwri_grammar::SlotKind,
        /// The immutable value observed for it.
        value: ContentDigest,
    },
    /// The adapter produced none, for the reason this recorded keyword names.
    Unsatisfied {
        /// The declared slot.
        slot: Name,
        /// The recorded failure keyword, as [`SlotFailure::keyword`] wrote it.
        failure: &'static str,
    },
}

impl RecordedSlot {
    /// One member of the recorded `candidate` object, read back.
    fn decode(name: &str, value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        let slot = Name::new(name).map_err(|_| RecordDecodeError::UnreadableValue {
            member: "candidate".to_owned(),
            value: name.to_owned(),
        })?;
        BodyReader::item("candidate", value, |reader| {
            match reader.optional_text("unsatisfied")? {
                Some(keyword) => Ok(Self::Unsatisfied {
                    slot,
                    failure: SlotFailure::recorded_keyword(keyword).ok_or_else(|| {
                        RecordDecodeError::UnreadableValue {
                            member: "unsatisfied".to_owned(),
                            value: keyword.to_owned(),
                        }
                    })?,
                }),
                None => Ok(Self::Satisfied {
                    slot,
                    kind: reader.named("kind", giwri_grammar::SlotKind::of_keyword)?,
                    value: reader.named("value", |value| value.parse().ok())?,
                }),
            }
        })
    }
}

/// What one recorded `WakingResult` states about the attempt's *outcome*, as
/// opposed to which attempt it was.
///
/// [`WakingResultFacts`] beside it answers the frontier's three questions and
/// stops there, deliberately: the frontier routes no evidence, so it reads
/// none. This is the other half its documentation names — "per-slot
/// candidates, harvested values, cleanup, timing … read by the [path] that
/// needs it, against the members its own bindings name" — read here by the
/// surface that explains one attempt to an operator.
///
/// It stops where the body stops being exactly stated.
/// [`AttemptOutcome::NeverRan`] records the sandbox's own rendered prose, and
/// no reader can turn that back into the [`giwri_sandbox::SandboxError`] it
/// came from, so this states the registered detail *code* and never
/// reconstructs a refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakingResultEvidence {
    id: RecordId,
    waking: WakingId,
    disposition: Disposition,
    detail: Option<DetailCode>,
    elapsed_ms: u64,
    candidates: Vec<RecordedSlot>,
    stdio: StdioFacts,
    cleanup: CleanupOutcome,
    secrets: crate::secret_resolution::RecordedSecretDelivery,
}

impl WakingResultEvidence {
    /// The terminal evidence one recorded `WakingResult` body states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record_projection(&body, |reader| {
            // `null` is how a resolved attempt states that it carries no detail,
            // so absence of a *code* is read from that exact spelling rather than
            // from any member that failed to be an object.
            let stated = reader.required_member("disposition_detail")?;
            let detail = if *stated == CanonicalJson::null() {
                None
            } else {
                Some(BodyReader::item("disposition_detail", stated, |detail| {
                    // The registered evidence value is the full decoder's to
                    // police; this projection routes on the code alone, and
                    // claims the evidence member only so the nested object
                    // reads completely.
                    let _ = detail.optional_member("terminal_evidence");
                    detail.named("code", DetailCode::of_keyword)
                })?)
            };
            Ok(Self {
                id: record_identity(reader, RecordKind::WakingResult)?,
                waking: reader.named("waking", |id| id.parse().ok())?,
                disposition: reader.named("disposition", Disposition::from_key)?,
                detail,
                elapsed_ms: reader.count("elapsed_ms")?,
                candidates: reader.object("candidate", |candidates| {
                    candidates
                        .entries()
                        .iter()
                        .map(|(name, value)| RecordedSlot::decode(name, value))
                        .collect::<Result<Vec<_>, _>>()
                })?,
                stdio: reader.object("stdio", StdioFacts::decode)?,
                cleanup: reader.object("cleanup", CleanupOutcome::decode)?,
                secrets: reader.object(
                    "secret_delivery",
                    crate::secret_resolution::RecordedSecretDelivery::decode,
                )?,
            })
        })
    }

    /// The durable identity of the record this evidence came from.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The attempt this is the terminal fact of.
    #[must_use]
    pub const fn waking(&self) -> WakingId {
        self.waking
    }

    /// The disposition the attempt was classified as.
    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.disposition
    }

    /// The registered detail code, absent exactly when the attempt resolved.
    #[must_use]
    pub const fn detail(&self) -> Option<DetailCode> {
        self.detail
    }

    /// What became of each of the payload's own streams.
    #[must_use]
    pub const fn stdio(&self) -> &StdioFacts {
        &self.stdio
    }

    /// The measured elapsed interval of the physical attempt.
    #[must_use]
    pub const fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    /// Every declared slot's recorded observation, satisfied or not.
    #[must_use]
    pub fn candidates(&self) -> &[RecordedSlot] {
        &self.candidates
    }

    /// What became of the private execution state afterwards.
    #[must_use]
    pub const fn cleanup(&self) -> &CleanupOutcome {
        &self.cleanup
    }

    /// The non-secret provenance of this attempt's payload secrets: what was
    /// required, how it was delivered, from which class of source, whether it
    /// resolved, and whether the ephemeral delivery state was removed. Never a
    /// secret value.
    #[must_use]
    pub const fn secrets(&self) -> &crate::secret_resolution::RecordedSecretDelivery {
        &self.secrets
    }
}

/// What one recorded `ActivationResolution` says about the Activation it
/// resolved.
///
/// The frontier asks a resolution two questions — which Activation is resolved,
/// and by which attempt — and this answers both. It is not a whole-record
/// decoder because the recorded `slot` map states each slot's immutable value
/// and not its declared [`giwri_grammar::SlotKind`]: the kind is a property
/// of the Summon's declared contract, which the pinned definition already
/// carries, so reconstructing a [`SlotCandidate`] from the body alone would
/// mean choosing a kind the body never stated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivationResolutionFacts {
    id: RecordId,
    activation: ActivationId,
    basis: Basis,
    continuation: Option<ExecutionContinuationId>,
}

// clone-accepted: the projection and full-value record intentionally share a small read API; a trait would couple distinct record views just to avoid trivial getters.
impl ActivationResolutionFacts {
    /// The resolution facts one recorded `ActivationResolution` body states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record_projection(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::ActivationResolution)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                basis: reader.named("basis", Basis::of_recorded)?,
                continuation: reader.optional_continuation()?,
            })
        })
    }

    /// The durable identity of the record these facts came from.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The Activation that is resolved.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// What these values are the values of: an attempt, or a substitution.
    #[must_use]
    pub const fn basis(&self) -> Basis {
        self.basis
    }

    /// The continuation that owns this resolution, when recorded.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }
}

/// What an `ActivationResolution`'s values are the values *of*.
///
/// A resolution used to name one thing — the attempt that produced it — and
/// exact substitution adds the second: a resolution reached without any
/// attempt, whose values are the values another Activation's resolution
/// already stated. The two are one member because they answer one question,
/// and they are an enumeration rather than an optional `WakingId` because
/// "resolved by nothing in particular" is not a state a resolution may be in.
///
/// The two spellings are discriminable without a tag: a [`WakingId`] is a bare
/// UUID and a [`RecordId`] is `kind:uuid`, so a body written before this
/// widening decodes as [`Self::Waking`] with no migration and no ambiguity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// The attempt whose values these are.
    Waking(WakingId),
    /// The prior `ActivationResolution` these values were substituted from.
    Substitution(RecordId),
}

impl Basis {
    /// The stable name of this basis kind, for a surface that groups by it.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Waking(_) => "waking",
            Self::Substitution(_) => "substitution",
        }
    }

    /// The attempt this basis names, absent for a substitution.
    #[must_use]
    pub const fn waking(self) -> Option<WakingId> {
        match self {
            Self::Waking(waking) => Some(waking),
            Self::Substitution(_) => None,
        }
    }

    /// The source resolution this basis names, absent for an attempt.
    #[must_use]
    pub const fn source(self) -> Option<RecordId> {
        match self {
            Self::Substitution(source) => Some(source),
            Self::Waking(_) => None,
        }
    }

    /// The basis one recorded spelling names, or `None` when it names none.
    ///
    /// A substitution basis that names a record of any other family is refused
    /// rather than carried: the values a substituted Activation exposes are
    /// another *resolution's* values, and a basis pointing at a Waking record
    /// or a Capture would be a claim this build cannot honour.
    #[must_use]
    pub fn of_recorded(value: &str) -> Option<Self> {
        if let Ok(waking) = value.parse::<WakingId>() {
            return Some(Self::Waking(waking));
        }
        let record = value.parse::<RecordId>().ok()?;
        (record.kind() == RecordKind::ActivationResolution).then_some(Self::Substitution(record))
    }
}

impl fmt::Display for Basis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Waking(waking) => waking.fmt(f),
            Self::Substitution(source) => source.fmt(f),
        }
    }
}

/// The semantic values that resolve one Activation for downstream dataflow.
///
/// Only slot values that participate in a resolution are ordinary downstream
/// outputs. Retained evidence from this or any other attempt remains historical
/// evidence and reaches a consumer only through an explicit `evidence-from`
/// binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationResolution {
    id: RecordId,
    activation: ActivationId,
    basis: Basis,
    continuation: Option<ExecutionContinuationId>,
    slots: Vec<SlotCandidate>,
}

// clone-accepted: the projection and full-value record intentionally share a small read API; a trait would couple distinct record views just to avoid trivial getters.
impl ActivationResolution {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::ActivationResolution;

    /// The resolution of `activation` on `basis`, exposing `slots`.
    #[must_use]
    pub const fn new(
        id: RecordId,
        activation: ActivationId,
        basis: Basis,
        slots: Vec<SlotCandidate>,
    ) -> Self {
        Self {
            id,
            activation,
            basis,
            continuation: None,
            slots,
        }
    }

    /// Assigns this resolution to its owning continuation.
    #[must_use]
    pub fn in_continuation(mut self, continuation: ExecutionContinuationId) -> Self {
        self.continuation = Some(continuation);
        self
    }

    /// The resolution every satisfied observation of `candidates` supports.
    #[must_use]
    pub fn of_candidates(
        id: RecordId,
        activation: ActivationId,
        basis: WakingId,
        candidates: &[SlotObservation],
    ) -> Self {
        Self::new(
            id,
            activation,
            Basis::Waking(basis),
            candidates
                .iter()
                .filter_map(SlotObservation::candidate)
                .cloned()
                .collect(),
        )
    }

    /// The current-run resolution of `activation` by substitution from the
    /// prior resolution `source`, exposing `slots`.
    ///
    /// The values are copied rather than referenced because the values *are*
    /// the resolution: a downstream consumer reads this Activation's slots
    /// through the ordinary path, and a resolution that named its values
    /// indirectly would make every consumer follow provenance to read a value.
    /// What is *not* copied is the identity: this is a fresh record of the
    /// current run, and `basis` is what says where its values came from.
    ///
    /// `slots` is built by the caller rather than read whole off the source,
    /// because a recorded resolution states each slot's *value* and not its
    /// declared [`giwri_grammar::SlotKind`] — see
    /// [`ActivationResolutionFacts`]. The kinds come from the current
    /// Activation's own declared contract, which key equality has already
    /// established is the source's contract too: the declared slot names and
    /// kinds are members of the exact-reuse key, so a source that shares the
    /// key declared exactly these.
    ///
    /// `id` comes first, as it does for [`Self::new`] and
    /// [`Self::of_candidates`].
    #[must_use]
    pub const fn of_substitution(
        id: RecordId,
        activation: ActivationId,
        source: RecordId,
        slots: Vec<SlotCandidate>,
    ) -> Self {
        Self::new(id, activation, Basis::Substitution(source), slots)
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// What these values are the values of: an attempt, or a substitution.
    #[must_use]
    pub const fn basis(&self) -> Basis {
        self.basis
    }

    /// The continuation that owns this resolution, when recorded.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }

    /// The declared slot values now available to downstream dataflow.
    #[must_use]
    pub fn slots(&self) -> &[SlotCandidate] {
        &self.slots
    }

    /// The value `slot` resolves to, when this resolution exposes one.
    #[must_use]
    pub fn value(&self, slot: &Name) -> Option<ContentDigest> {
        self.slots
            .iter()
            .find(|candidate| candidate.slot() == slot)
            .map(SlotCandidate::value)
    }

    /// Every immutable value this record references.
    #[must_use]
    pub fn referenced_values(&self) -> Vec<ContentDigest> {
        self.slots.iter().map(SlotCandidate::value).collect()
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let members = vec![
            member(
                "activation",
                CanonicalJson::string(self.activation.to_string()),
            ),
            member("basis", CanonicalJson::string(self.basis.to_string())),
            member("id", CanonicalJson::string(self.id.to_string())),
            member(
                "slot",
                CanonicalJson::object_of_distinct_members(
                    self.slots
                        .iter()
                        .map(|candidate| {
                            member(
                                candidate.slot().as_str(),
                                CanonicalJson::string(candidate.value().to_string()),
                            )
                        })
                        .collect(),
                ),
            ),
        ];
        body(
            members
                .into_iter()
                .chain(self.continuation.map(|continuation| {
                    member(
                        "continuation",
                        CanonicalJson::string(continuation.to_string()),
                    )
                }))
                .collect(),
        )
    }
}

/// The slot values one recorded `ActivationResolution` body states, by name.
///
/// A second, narrower projection beside [`ActivationResolutionFacts`] rather
/// than a widening of it: that one is `Copy` and answers the frontier's two
/// questions, and this one answers substitution's — *what values would be
/// copied*. Neither reconstructs a whole [`SlotCandidate`], because the body
/// states each slot's value and not its declared kind, and choosing a kind the
/// body never stated is exactly the invention a decoder must not perform.
///
/// # Errors
///
/// Returns [`RecordDecodeError`] when the body is not one this build can read,
/// or names a value that is not a content identity.
pub fn recorded_slot_values(bytes: &[u8]) -> Result<Vec<(Name, ContentDigest)>, RecordDecodeError> {
    let body = parsed(bytes)?;
    BodyReader::of_record_projection(&body, |reader| {
        reader.object("slot", |slots| {
            slots
                .entries()
                .iter()
                .map(|(name, value)| {
                    let slot = Name::new(name).map_err(|_| RecordDecodeError::UnreadableValue {
                        member: "slot".to_owned(),
                        value: name.clone(),
                    })?;
                    let text = value
                        .text()
                        .ok_or_else(|| BodyReader::wrong_shape("slot", "a string"))?;
                    let digest = text.parse::<ContentDigest>().map_err(|_| {
                        RecordDecodeError::UnreadableValue {
                            member: name.clone(),
                            value: text.to_owned(),
                        }
                    })?;
                    Ok((slot, digest))
                })
                .collect()
        })
    })
}

/// The semantic fate a terminal attempt determined for its Activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationFate {
    /// The Activation resolved, and these are its downstream values.
    Resolved(ActivationResolution),
    /// The Activation is terminal without a semantic result value.
    Terminal(TerminalDisposition),
}

impl ActivationFate {
    /// The Activation this fate settles.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        match self {
            Self::Resolved(resolution) => resolution.activation,
            Self::Terminal(disposition) => disposition.activation(),
        }
    }

    /// The disposition this fate is.
    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        match self {
            Self::Resolved(_) => Disposition::Resolved,
            Self::Terminal(disposition) => disposition.disposition(),
        }
    }

    /// The resolution this fate is, when the Activation resolved.
    ///
    /// A terminal disposition carries no semantic value, so a caller reaching
    /// for downstream values asks this rather than matching an arm it has
    /// nothing to do with.
    #[must_use]
    pub const fn resolution(&self) -> Option<&ActivationResolution> {
        match self {
            Self::Resolved(resolution) => Some(resolution),
            Self::Terminal(_) => None,
        }
    }

    /// The durable identity of the record carrying this fate.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        match self {
            Self::Resolved(resolution) => resolution.id,
            Self::Terminal(disposition) => disposition.id(),
        }
    }

    /// The identity domain this fate's canonical body is digested in.
    #[must_use]
    pub const fn domain(&self) -> DigestDomain {
        match self {
            Self::Resolved(_) => ActivationResolution::DOMAIN,
            Self::Terminal(_) => TerminalDisposition::DOMAIN,
        }
    }

    /// The canonical RFC 8785 bytes of the record body carrying this fate.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        match self {
            Self::Resolved(resolution) => resolution.to_canonical_bytes(),
            Self::Terminal(disposition) => disposition.to_canonical_bytes(),
        }
    }
}

/// Why a terminal group would not have been one truthful fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalGroupError {
    /// The fate settles a different Activation than the attempt attempted.
    DivergentActivation {
        /// The Activation the result names.
        result: ActivationId,
        /// The Activation the fate names.
        fate: ActivationId,
    },
    /// The fate is a different disposition than the attempt was classified as.
    DivergentDisposition {
        /// The disposition the classification reached.
        classified: Disposition,
        /// The disposition the fate claims.
        fate: Disposition,
    },
    /// The resolution names a different basis than the attempt that produced
    /// it — a different attempt, or a substitution, which is a resolution
    /// reached without any attempt and therefore never a terminal group's.
    DivergentBasis {
        /// The attempt whose result this is.
        result: WakingId,
        /// The basis the resolution names.
        basis: Basis,
    },
    /// No admitted `Waking` authorizes the attempt this result reports. A
    /// terminal fact of an attempt that was never launch-authorized is forged
    /// history, whatever its bytes say.
    UnauthorizedAttempt {
        /// The attempt the result claims to be the outcome of.
        attempt: WakingId,
    },
    /// An admitted `Waking` authorizes the attempt, but for a different
    /// Activation than the result attributes it to.
    MisauthorizedActivation {
        /// The attempt both records name.
        attempt: WakingId,
        /// The Activation the authorizing Waking was for.
        authorized: ActivationId,
        /// The Activation the result attributes the attempt to.
        claimed: ActivationId,
    },
}

impl fmt::Display for TerminalGroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DivergentActivation { result, fate } => write!(
                f,
                "the attempt attempted {result} but the fate settles {fate}"
            ),
            Self::DivergentDisposition { classified, fate } => write!(
                f,
                "the attempt was classified '{}' and the fate claims '{}'",
                classified.key(),
                fate.key()
            ),
            Self::DivergentBasis { result, basis } => write!(
                f,
                "this is the result of {result} and the resolution is based on {basis}"
            ),
            Self::UnauthorizedAttempt { attempt } => write!(
                f,
                "no admitted Waking authorizes attempt {attempt}; a terminal fact cannot precede \
                 its launch authorization"
            ),
            Self::MisauthorizedActivation {
                attempt,
                authorized,
                claimed,
            } => write!(
                f,
                "attempt {attempt} was authorized for {authorized} but this result attributes it \
                 to {claimed}"
            ),
        }
    }
}

impl std::error::Error for TerminalGroupError {}

/// Why recording an execution record did not succeed.
#[derive(Debug)]
pub enum ExecutionRecordError {
    /// The records would not have described one truthful fact.
    Group(TerminalGroupError),
    /// The store could not make the records durable.
    Storage(StoreError),
}

// clone-accepted: Display and source over a Group/Storage error pair; a macro generating both impls for ExecutionRecordError and SubstitutionError would hide that the two Group variants carry different group-error types with their own messages
impl fmt::Display for ExecutionRecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group(error) => error.fmt(f),
            Self::Storage(error) => error.fmt(f),
        }
    }
}

// clone-accepted: source() over the same Group/Storage pair as the Display above; kept literal with it
impl std::error::Error for ExecutionRecordError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Group(error) => Some(error),
            Self::Storage(error) => Some(error),
        }
    }
}

impl From<StoreError> for ExecutionRecordError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

impl From<TerminalGroupError> for ExecutionRecordError {
    fn from(value: TerminalGroupError) -> Self {
        Self::Group(value)
    }
}

/// Which admitted `Waking` record authorized which attempt, remembered for as
/// long as the executor that admitted it runs.
///
/// # Why an index, and why only in memory
///
/// A terminal fact may not precede the Waking it is the outcome of, and
/// [`record_terminal`] proves that by reading the registry. The registry is
/// keyed by the *record's* identity while the result names the *attempt's*, so
/// the only way to find the admission from the result alone is to enumerate the
/// whole `Waking` family, load each body, and decode it. That is linear in the
/// project's history per terminal and quadratic across a run's attempts, on the
/// completion path of every Waking — history a long-lived project accumulates
/// forever, re-read to answer a question this process already knows the answer
/// to.
///
/// So the executor remembers what it admitted. `record_waking` records the
/// attempt and the record that authorized it here; `record_terminal` asks here
/// first and, on a hit, loads and validates *that one* body through exactly the
/// checks the enumeration applies to every body — the same trusted CAS read
/// against the identity that named it, the same decoder, the same refusal of a
/// body stating an identity other than the key it was admitted under. An index
/// entry is a shortcut to a body, never a substitute for reading one.
///
/// A miss falls back to the enumeration, and a miss is the ordinary case for
/// anything this process did not itself admit: a restarted engine, a recovery,
/// a second executor finishing an attempt a first one authorized. That is why
/// nothing durable is added. The index is a cache of a question storage can
/// always answer, so losing it costs a scan and never an answer — and a new
/// durable record family would have to be frozen, migrated, and verified for a
/// fact that is already recorded.
#[derive(Debug, Default)]
pub struct WakingAdmissions {
    /// Interior mutability because admitting is not conceptually a mutation of
    /// the executor: an executor that records a Waking is doing the same thing
    /// to itself as one that does not, and threading `&mut` through the launch
    /// path to hold a cache would say otherwise.
    admitted: std::sync::Mutex<std::collections::HashMap<WakingId, RecordId>>,
}

impl WakingAdmissions {
    /// The index an executor starts with: empty, and answering nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Remembers that `record` admitted `attempt`.
    fn remember(&self, attempt: WakingId, record: RecordId) {
        if let Ok(mut admitted) = self.admitted.lock() {
            admitted.insert(attempt, record);
        }
    }

    /// Which record admitted `attempt`, when this index saw it happen.
    ///
    /// A poisoned lock answers `None`, which is the fallback answer: a
    /// panicking writer is a reason to re-read storage, not to refuse.
    fn record_for(&self, attempt: WakingId) -> Option<RecordId> {
        self.admitted.lock().ok()?.get(&attempt).copied()
    }
}

/// Makes one Waking authoritative, which is what authorizes user code to run.
///
/// The body is preserved and the identity admitted in its own transaction.
/// Returning is the boundary; a caller that has not seen this return has no
/// authority to spawn anything, and nothing this function is handed could spawn
/// anything if it wanted to.
///
/// `decision` is the `exact` reuse miss this attempt exists *because of*, and
/// it is admitted in the same transaction rather than beside it. A miss is only
/// true of the attempt it authorized: recorded alone it would be a claim that
/// substitution was declined for an Activation nothing then attempted, and an
/// interruption between two transactions would leave exactly that. A Summon
/// declaring `never` passes `None` — its miss is explained by the resolved
/// keyword and the absence of any decision, and a record for it would be a
/// second answer to a question the definition already answers.
///
/// # Errors
///
/// Returns [`ExecutionRecordError::Storage`] when the body could not be
/// preserved or the admission could not finalize. A caller that receives one
/// must not spawn: the attempt was never authorized.
pub fn record_waking<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    admissions: &WakingAdmissions,
    waking: &Waking,
    decision: Option<&ReuseDecision>,
) -> Result<Finalized, ExecutionRecordError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved = content.preserve(Waking::DOMAIN, &waking.to_canonical_bytes())?;
    let explained = match decision {
        Some(decision) => Some((
            decision.id(),
            content.preserve(ReuseDecision::DOMAIN, &decision.to_canonical_bytes())?,
        )),
        None => None,
    };
    let mut transaction = registry.begin()?;
    transaction.admit(waking.id(), preserved)?;
    if let Some((id, body)) = explained {
        transaction.admit(id, body)?;
    }
    let finalized = transaction.finalize()?;
    // Only after the admission is durable. An index entry naming a record the
    // registry never accepted would send `record_terminal` to a digest that is
    // not there, and its fallback would find the same absence more slowly.
    admissions.remember(waking.waking(), waking.id());
    Ok(finalized)
}

/// Records the terminal fact of one attempt and, when that attempt determines
/// it, the Activation's semantic fate — atomically.
///
/// `fate` is `None` exactly when the attempt does not settle the Activation.
/// The `WakingResult` then records alone and the Activation stays unresolved,
/// which is the recorded state meaning *a terminal attempt was observed and
/// another may still be allowed*.
///
/// # Errors
///
/// Returns [`ExecutionRecordError::Group`] when the records would not describe
/// one truthful fact — decided before anything is preserved — and
/// [`ExecutionRecordError::Storage`] when the group could not become durable.
pub fn record_terminal<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    admissions: &WakingAdmissions,
    result: &WakingResult,
    fate: Option<&ActivationFate>,
) -> Result<Finalized, ExecutionRecordError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if let Some(fate) = fate {
        agree(result, fate)?;
    }

    // The attempt must have been launch-authorized: a terminal fact cannot
    // precede the Waking it is the outcome of. This is a read of the same
    // registry through the same trusted decode ordinary recovery uses — the
    // Waking is admitted before its result on the executor recording both — so
    // it needs no distributed coordination, only that the authorization it
    // names is present here and for the Activation it claims.
    authorize_attempt(content, registry, admissions, result)?;

    // Every referenced value first — the result's and, when the attempt
    // settles the Activation, the resolution's. `Preserved` is unforgeable, so
    // a body that named content the store could not provide has no way to
    // reach the transaction below.
    let resolved_values = fate
        .and_then(ActivationFate::resolution)
        .map(ActivationResolution::referenced_values)
        .unwrap_or_default();
    let referenced = result
        .referenced_values()
        .into_iter()
        .chain(resolved_values);
    if let Some(absent) = first_absent(content, referenced)? {
        return Err(ExecutionRecordError::Storage(StoreError::new(
            absent.to_string(),
            giwri_store::StoreErrorKind::MissingContent,
        )));
    }

    let result_body = content.preserve(WakingResult::DOMAIN, &result.to_canonical_bytes())?;
    let fate_body = match fate {
        Some(fate) => Some(content.preserve(fate.domain(), &fate.to_canonical_bytes())?),
        None => None,
    };

    let mut transaction = registry.begin()?;
    transaction.admit(result.id(), result_body)?;
    if let (Some(fate), Some(body)) = (fate, fate_body) {
        transaction.admit(fate.id(), body)?;
    }
    Ok(transaction.finalize()?)
}

/// The first value of `referenced` the store cannot produce, or `None` when it
/// can produce all of them.
///
/// The one place the preserve-before-record obligation of §"every body is
/// preserved before any identity is admitted" is *checked* for referenced
/// values, shared by every admission entry point that carries them rather than
/// copied into each. What each caller does with an absence is its own — a
/// terminal group answers with the store's own vocabulary for missing content,
/// a substitution group with the refusal that says the source was reclaimed
/// between the lookup and the admission — but *which* values must be present,
/// and how the question is asked, is one implementation.
pub(crate) fn first_absent<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    referenced: impl IntoIterator<Item = ContentDigest>,
) -> Result<Option<ContentDigest>, StoreError> {
    for value in referenced {
        if !content.contains(&value)? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// Refuses a terminal fact whose attempt no admitted `Waking` authorizes, or
/// whose Activation the authorizing Waking disagrees with.
///
/// Composed from the ordinary trusted reads: a body is loaded through the CAS
/// read that verifies it against the identity that named it, then decoded
/// through the one decoder. Nothing is written.
///
/// *Which* bodies are read is the only thing [`WakingAdmissions`] changes. On a
/// hit it names the one record to read and the checks below run against that
/// body exactly as they run against an enumerated one; on a miss —
/// or on an entry storage no longer agrees with, which is a stale index and not
/// a refusal — [`RecordRegistry::enumerate`] lists the whole `Waking` family
/// and every body is read in turn, which is the answer that never depends on
/// what this process happens to remember.
fn authorize_attempt<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    admissions: &WakingAdmissions,
    result: &WakingResult,
) -> Result<(), ExecutionRecordError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if let Some(record) = admissions.record_for(result.waking())
        && let Some(registered) = registry.lookup(record)?
        && let Some(answer) = authorized_by(content, &registered, result)?
    {
        return answer;
    }
    for registered in registry.enumerate(Some(RecordKind::Waking))? {
        if let Some(answer) = authorized_by(content, &registered, result)? {
            return answer;
        }
    }
    Err(ExecutionRecordError::Group(
        TerminalGroupError::UnauthorizedAttempt {
            attempt: result.waking(),
        },
    ))
}

/// Whether `registered` is the admission that authorized `result`.
///
/// `None` means it is some other attempt's Waking and the caller should keep
/// looking. `Some` is the whole answer: the authorization, or the refusal of a
/// terminal whose Waking names a different Activation.
///
/// One function, so that the indexed read and the enumerated read cannot apply
/// different checks to the same body. Every check here is about *this* body: it
/// is loaded through the CAS read that verifies it against the digest the
/// registry named, decoded through the one decoder, and refused if it states an
/// identity other than the key it was admitted under.
fn authorized_by<P>(
    content: &ContentStore<P>,
    registered: &giwri_store::RegisteredRecord,
    result: &WakingResult,
) -> Result<Option<Result<(), ExecutionRecordError>>, ExecutionRecordError>
where
    P: PhysicalObjectStore,
{
    let bytes = content.load(&registered.digest())?;
    let waking = Waking::decode(&bytes).map_err(|error| {
        ExecutionRecordError::Storage(StoreError::new(
            registered.id().to_string(),
            giwri_store::StoreErrorKind::MalformedTreeRecord(error.to_string()),
        ))
    })?;
    // A Waking authorizes only under the identity its own body states:
    // `record_waking` admits the body under `Waking::id`, so a registry key
    // pointing at a body stating another identity is corrupted or forged
    // authority, refused rather than read past.
    if waking.id() != registered.id() {
        return Ok(Some(Err(ExecutionRecordError::Storage(misadmitted(
            registered.id(),
            waking.id(),
        )))));
    }
    if waking.waking() != result.waking() {
        return Ok(None);
    }
    if waking.activation() != result.activation() {
        return Ok(Some(Err(ExecutionRecordError::Group(
            TerminalGroupError::MisauthorizedActivation {
                attempt: result.waking(),
                authorized: waking.activation(),
                claimed: result.activation(),
            },
        ))));
    }
    Ok(Some(Ok(())))
}

/// The located storage rejection for a record admitted under one identity
/// whose decoded body states another.
///
/// [`record_waking`] and [`record_terminal`] admit every body under the
/// identity the body itself states, so an admission whose body states a
/// different one is corrupted or forged history — named with the store's own
/// vocabulary for an identity pointed at the wrong body, never a skippable
/// entry.
pub(crate) fn misadmitted(admitted: RecordId, stated: RecordId) -> StoreError {
    StoreError::new(
        format!("{admitted} is admitted with a body that states {stated}"),
        giwri_store::StoreErrorKind::RecordIdentityConflict,
    )
}

/// Refuses a pairing in which the attempt fact and the Activation fact would
/// disagree.
fn agree(result: &WakingResult, fate: &ActivationFate) -> Result<(), TerminalGroupError> {
    if result.activation() != fate.activation() {
        return Err(TerminalGroupError::DivergentActivation {
            result: result.activation(),
            fate: fate.activation(),
        });
    }
    if result.classification().disposition() != fate.disposition() {
        return Err(TerminalGroupError::DivergentDisposition {
            classified: result.classification().disposition(),
            fate: fate.disposition(),
        });
    }
    if let ActivationFate::Resolved(resolution) = fate
        && resolution.basis() != Basis::Waking(result.waking())
    {
        return Err(TerminalGroupError::DivergentBasis {
            result: result.waking(),
            basis: resolution.basis(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activation::ReuseOutcome;
    use crate::materialization_cache::{CopyMechanism, MaterializationCache};
    use crate::runtime_fixture::any_obtained_runtime;
    use crate::slot_observation::SlotFailure;
    use crate::terminal::{DispositionDetail, TerminalClassification};
    use crate::view_assembly::{BoundScope, MaterializationSource, ViewSpec, assemble};
    use giwri_domain::{ClockQuality, ExecutionContinuationId, TreeEntry, TreeRecord};
    use giwri_grammar::{RitualDocument, RuntimeDefinition, Summon};
    use giwri_ritual::ValidatedRitual;
    use giwri_sandbox::TerminalOutcome;
    use giwri_store::AssumedDurable;
    use giwri_store::{
        Continue, DurabilityObservation, DurabilityObserver, MemoryObjectStore,
        MemoryRecordRegistry, RegistryFailPoint,
    };
    use std::collections::BTreeMap;
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
    use std::time::Duration;

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical name")
    }

    /// One `WakingResult` body stating `candidate` and `cleanup`, and the
    /// ordinary exact members beside them.
    ///
    /// The two members below are the only ones whose recorded vocabulary a
    /// body can get wrong, so this is what the reader that refuses rather than
    /// guesses is exercised against.
    fn evidence_body(candidate: CanonicalJson, cleanup: CanonicalJson) -> Vec<u8> {
        body(vec![
            member("candidate", candidate),
            member("cleanup", cleanup),
            member(
                "disposition",
                CanonicalJson::string(Disposition::Resolved.key()),
            ),
            member("disposition_detail", CanonicalJson::null()),
            member("elapsed_ms", CanonicalJson::integer(7)),
            member(
                "id",
                CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
            ),
            member(
                "secret_delivery",
                SecretDeliveryProvenance::default().to_canonical_value(),
            ),
            member("stdio", StdioFacts::undrained().to_canonical_value()),
            member(
                "waking",
                CanonicalJson::string(WakingId::generate().to_string()),
            ),
        ])
    }

    /// A recorded detail code reads back through the evidence half too, with
    /// its registered terminal-evidence member claimed alongside the code.
    #[test]
    fn evidence_reads_a_recorded_detail_code_back() {
        let detail = CanonicalJson::object_of_distinct_members(vec![
            member("code", CanonicalJson::string("timeout")),
            member("terminal_evidence", CanonicalJson::null()),
        ]);
        let stated = body(vec![
            member(
                "candidate",
                CanonicalJson::object_of_distinct_members(Vec::new()),
            ),
            member("cleanup", cleanup_value("removed")),
            member(
                "disposition",
                CanonicalJson::string(Disposition::Resolved.key()),
            ),
            member("disposition_detail", detail),
            member("elapsed_ms", CanonicalJson::integer(7)),
            member(
                "id",
                CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
            ),
            member(
                "secret_delivery",
                SecretDeliveryProvenance::default().to_canonical_value(),
            ),
            member("stdio", StdioFacts::undrained().to_canonical_value()),
            member(
                "waking",
                CanonicalJson::string(WakingId::generate().to_string()),
            ),
        ]);
        let evidence = WakingResultEvidence::decode(&stated).expect("the detail reads back");
        assert_eq!(evidence.detail(), Some(DetailCode::Timeout));
    }

    /// A detail code this build does not register is refused naming the
    /// member, through the same reader every recorded code arrives by.
    #[test]
    fn an_unregistered_detail_code_is_refused_by_name() {
        let detail = CanonicalJson::object_of_distinct_members(vec![
            member("code", CanonicalJson::string("necromancy")),
            member("terminal_evidence", CanonicalJson::null()),
        ]);
        let stated = body(vec![
            member(
                "candidate",
                CanonicalJson::object_of_distinct_members(Vec::new()),
            ),
            member("cleanup", cleanup_value("removed")),
            member(
                "disposition",
                CanonicalJson::string(Disposition::Resolved.key()),
            ),
            member("disposition_detail", detail),
            member("elapsed_ms", CanonicalJson::integer(7)),
            member(
                "id",
                CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
            ),
            member(
                "secret_delivery",
                SecretDeliveryProvenance::default().to_canonical_value(),
            ),
            member("stdio", StdioFacts::undrained().to_canonical_value()),
            member(
                "waking",
                CanonicalJson::string(WakingId::generate().to_string()),
            ),
        ]);
        let refused =
            WakingResultEvidence::decode(&stated).expect_err("an unregistered code is refused");
        assert!(
            matches!(&refused, RecordDecodeError::UnreadableValue { member, .. } if member == "code"),
            "{refused:?}"
        );
    }

    /// A cleanup member stating an outcome and no detail beside it.
    fn cleanup_value(outcome: &str) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![member(
            "outcome",
            CanonicalJson::string(outcome),
        )])
    }

    /// Cleanup is the one terminal member a body states losslessly, so every
    /// outcome reads back as what was written — and an outcome this build does
    /// not record is refused rather than interpreted.
    #[test]
    fn recorded_cleanup_reads_back_every_outcome_and_refuses_an_unrecorded_one() {
        let empty = CanonicalJson::object_of_distinct_members(Vec::new());
        for expected in [
            CleanupOutcome::Removed,
            CleanupOutcome::Retained,
            CleanupOutcome::Failed("the view was busy".to_owned()),
        ] {
            let written = expected.to_canonical_value();
            let evidence =
                WakingResultEvidence::decode(&evidence_body(empty.clone(), written)).unwrap();
            assert_eq!(evidence.cleanup(), &expected);
            assert_eq!(evidence.elapsed_ms(), 7);
            assert_eq!(evidence.disposition(), Disposition::Resolved);
            assert_eq!(evidence.detail(), None);
            assert!(evidence.candidates().is_empty());
        }

        let satisfied = CanonicalJson::object_of_distinct_members(vec![member(
            "report",
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("file")),
                member(
                    "value",
                    CanonicalJson::string(
                        store()
                            .preserve(DigestDomain::FileContent, b"hi")
                            .expect("a preserved payload")
                            .digest()
                            .to_string(),
                    ),
                ),
            ]),
        )]);
        let evidence =
            WakingResultEvidence::decode(&evidence_body(satisfied, cleanup_value("removed")))
                .expect("a satisfied slot reads back whole");
        assert_eq!(evidence.candidates().len(), 1);
        assert_eq!(evidence.clone(), evidence);
        assert_eq!(evidence.candidates()[0].clone(), evidence.candidates()[0]);
        assert!(format!("{evidence:?}").contains("Satisfied"));

        let unrecorded = evidence_body(empty.clone(), cleanup_value("abandoned"));
        assert_eq!(
            WakingResultEvidence::decode(&unrecorded).unwrap_err(),
            RecordDecodeError::UnreadableValue {
                member: "outcome".to_owned(),
                value: "abandoned".to_owned(),
            }
        );

        // A refusal states its own detail, so a body that claims one without
        // stating it is incomplete rather than generously interpreted.
        let detached = evidence_body(empty, cleanup_value("failed"));
        assert_eq!(
            WakingResultEvidence::decode(&detached).unwrap_err(),
            RecordDecodeError::MissingMember("detail".to_owned())
        );
    }

    /// The `secret_delivery` member is read through the same trusted reader
    /// as every other member, and refuses just as truthfully when its own
    /// recorded shape does not decode.
    #[test]
    fn a_malformed_secret_delivery_member_is_refused() {
        let empty = CanonicalJson::object_of_distinct_members(Vec::new());
        let malformed = body(vec![
            member("candidate", empty),
            member("cleanup", cleanup_value("removed")),
            member(
                "disposition",
                CanonicalJson::string(Disposition::Resolved.key()),
            ),
            member("disposition_detail", CanonicalJson::null()),
            member("elapsed_ms", CanonicalJson::integer(7)),
            member(
                "id",
                CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
            ),
            member(
                "secret_delivery",
                CanonicalJson::object_of_distinct_members(vec![
                    member("secret", CanonicalJson::array(Vec::new())),
                    member(
                        "cleanup",
                        CanonicalJson::object_of_distinct_members(vec![member(
                            "outcome",
                            CanonicalJson::string("not-a-real-outcome"),
                        )]),
                    ),
                ]),
            ),
            member("stdio", StdioFacts::undrained().to_canonical_value()),
            member(
                "waking",
                CanonicalJson::string(WakingId::generate().to_string()),
            ),
        ]);
        assert_eq!(
            WakingResultEvidence::decode(&malformed).unwrap_err(),
            RecordDecodeError::UnreadableValue {
                member: "outcome".to_owned(),
                value: "not-a-real-outcome".to_owned(),
            }
        );
    }

    /// The recorded `candidate` object is keyed by declared slot name, so both
    /// its keys and its unsatisfied vocabulary are refused when they name
    /// nothing this build admits.
    #[test]
    fn a_recorded_candidate_that_names_nothing_this_build_admits_is_refused() {
        let cleanup = cleanup_value("removed");
        let unnamed = CanonicalJson::object_of_distinct_members(vec![member(
            "",
            CanonicalJson::object_of_distinct_members(vec![member(
                "unsatisfied",
                CanonicalJson::string("missing"),
            )]),
        )]);
        assert_eq!(
            WakingResultEvidence::decode(&evidence_body(unnamed, cleanup.clone())).unwrap_err(),
            RecordDecodeError::UnreadableValue {
                member: "candidate".to_owned(),
                value: String::new(),
            }
        );

        let unknown_failure = CanonicalJson::object_of_distinct_members(vec![member(
            "report",
            CanonicalJson::object_of_distinct_members(vec![member(
                "unsatisfied",
                CanonicalJson::string("bored"),
            )]),
        )]);
        assert_eq!(
            WakingResultEvidence::decode(&evidence_body(unknown_failure, cleanup)).unwrap_err(),
            RecordDecodeError::UnreadableValue {
                member: "unsatisfied".to_owned(),
                value: "bored".to_owned(),
            }
        );
    }

    fn view_path(value: &str) -> ViewPath {
        ViewPath::new(value).expect("an absolute view path")
    }

    fn digest(bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, bytes)
    }

    fn encoded(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).expect("canonical bytes are UTF-8")
    }

    fn fixture(body: &str) -> ValidatedRitual {
        let document = format!(
            "giwri_schema = \"0.5.0\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\ncommand = [\"make\"]\n{body}"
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

    /// One authored Summon body, read twice: once for the Summon and once
    /// for the Runtime the same fixture resolves it to.
    const CEILING: &str = "timeout = \"15m\"\n";

    fn planned() -> ActivationPlan {
        ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(CEILING),
            &runtime_of(CEILING),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        )
    }

    fn envelope() -> EnvelopeSummary {
        EnvelopeSummary::new(
            vec![EnvelopeScope::new(view_path("/dist"), BindingKind::Create)],
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::sandboxed(Duration::from_secs(900)),
        )
    }

    fn waking_of(plan: &ActivationPlan, id: WakingId) -> Waking {
        Waking::new(
            plan.mint_record(RecordKind::Waking),
            id,
            plan,
            ReuseOutcome::Miss,
            None,
            &any_obtained_runtime(),
            envelope(),
            SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        )
    }

    fn candidate(slot: &str, bytes: &[u8]) -> SlotObservation {
        SlotObservation::satisfied(SlotCandidate::new(
            name(slot),
            giwri_grammar::SlotKind::File,
            digest(bytes),
        ))
    }

    fn result_of(
        plan: &ActivationPlan,
        waking: WakingId,
        classification: TerminalClassification,
        candidates: Vec<SlotObservation>,
    ) -> WakingResult {
        WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            waking,
            plan.activation(),
            classification,
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
            candidates,
            StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
            ObservationDuration::from_millis(9_000),
        )
    }

    /// An observer that stops the first registry transaction it sees at one
    /// named boundary, which is how a crash there is reproduced without one.
    #[derive(Debug)]
    struct StopOnce {
        point: RegistryFailPoint,
        skip: AtomicUsize,
        armed: AtomicBool,
    }

    impl StopOnce {
        fn at(point: RegistryFailPoint) -> Arc<Self> {
            Self::at_after(point, 0)
        }

        /// Lets `skip` matching boundaries through before aborting the next
        /// one, so a test can record its authorizing Waking through the same
        /// observed registry and still interrupt a later transaction.
        fn at_after(point: RegistryFailPoint, skip: usize) -> Arc<Self> {
            Arc::new(Self {
                point,
                skip: AtomicUsize::new(skip),
                armed: AtomicBool::new(true),
            })
        }
    }

    impl DurabilityObserver for StopOnce {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            if point != self.point {
                return Continue::Proceed;
            }
            if self.skip.load(AtomicOrdering::SeqCst) > 0 {
                self.skip.fetch_sub(1, AtomicOrdering::SeqCst);
                return Continue::Proceed;
            }
            if self.armed.swap(false, AtomicOrdering::SeqCst) {
                return Continue::Abort;
            }
            Continue::Proceed
        }
    }

    /// Everything a Waking is required to carry appears, and the first attempt
    /// at an Activation names no previous one rather than naming one as null.
    #[test]
    fn a_waking_body_carries_the_facts_that_identify_the_physical_attempt() {
        let plan = planned();
        let waking_id = WakingId::generate();
        let waking = waking_of(&plan, waking_id);

        let rendered = encoded(waking.to_canonical_bytes());
        for expected in [
            format!(r#""activation":"{}""#, plan.activation()),
            r#""ambiguous_retry":"safe""#.to_owned(),
            r#""attempt_ordinal":0"#.to_owned(),
            r#""authorized_at":{"clock":"synchronized","utc_ms":1724700000000}"#.to_owned(),
            format!(r#""continuation":"{}""#, plan.continuation()),
            concat!(
                r#""envelope":{"ceilings":{"core_file_bytes":0,"core_file_status":"enforced","#,
                r#""scratch_bytes":1073741824,"scratch_entries":65536,"#,
                r#""scratch_status":"enforced","wall_clock_ms":900000},"network":"denied","#,
                r#""scope":[{"kind":"create","path":"/dist"}],"#,
                r#""stderr":{"mode":"uncaptured"},"stdout":{"mode":"uncaptured"}}"#
            )
            .to_owned(),
            format!(r#""executor":"{}""#, waking.executor()),
            format!(r#""effective_gid":{}"#, waking.effective_gid()),
            format!(r#""effective_uid":{}"#, waking.effective_uid()),
            format!(r#""resolved_input_set":"{}""#, plan.resolved_inputs()),
            r#""reuse":"miss""#.to_owned(),
            r#""reuse_policy":"never""#.to_owned(),
            r#""sandbox":"unsandboxed""#.to_owned(),
            r#""summon":"build""#.to_owned(),
            format!(r#""waking":"{waking_id}""#),
            r#""schema":5"#.to_owned(),
        ] {
            assert!(
                rendered.contains(&expected),
                "missing {expected} in {rendered}"
            );
        }
        assert!(
            !rendered.contains("previous_waking"),
            "a first attempt follows nothing, and an explicit null would claim otherwise"
        );
        assert!(
            !rendered.contains("reuse_key"),
            "a weak realization identity yields no key, and an explicit null would claim one \
             whose value went unrecorded"
        );

        let earlier = WakingId::generate();
        let retried = waking_of(
            &plan.clone().at(AttemptCoordinates::after(1, earlier)),
            waking_id,
        );
        let retried_bytes = encoded(retried.to_canonical_bytes());
        assert!(retried_bytes.contains(&format!(r#""previous_waking":"{earlier}""#)));
        assert!(retried_bytes.contains(r#""attempt_ordinal":1"#));

        assert_eq!(waking.waking(), waking_id);
        assert_eq!(waking.activation(), plan.activation());
        assert_eq!(waking.continuation(), plan.continuation());
        assert_eq!(
            waking.ambiguous_retry(),
            giwri_grammar::AmbiguousRetry::Safe
        );
        assert_eq!(waking.sandbox(), SandboxKind::Unsandboxed);
        assert_eq!(waking.coordinates(), AttemptCoordinates::first());
        assert_eq!(
            waking.envelope().ceilings().wall_clock(),
            Duration::from_secs(900)
        );
        assert_eq!(waking.id().kind(), RecordKind::Waking);
        assert_eq!(waking.clone(), waking);
        assert!(format!("{waking:?}").contains("Waking"));
    }

    /// The launch authority is read back exactly as it was written, which is
    /// what lets recovery obey the effective policy *this attempt* was
    /// authorized under instead of recomputing one from a definition that may
    /// have moved on.
    #[test]
    fn a_recorded_waking_reads_back_as_the_attempt_it_authorized() {
        let plan = planned();
        let first = waking_of(&plan, WakingId::generate());
        let earlier = WakingId::generate();
        let retried = waking_of(
            &plan.clone().at(AttemptCoordinates::after(2, earlier)),
            WakingId::generate(),
        );

        for waking in [&first, &retried] {
            let bytes = waking.to_canonical_bytes();
            let decoded = Waking::decode(&bytes).expect("a Waking reads back");
            assert_eq!(&decoded, waking, "every member survives the round trip");
            assert_eq!(
                decoded.to_canonical_bytes(),
                bytes,
                "and re-encoding is byte-identical, so identity is preserved"
            );
        }
        assert_eq!(
            Waking::decode(&retried.to_canonical_bytes())
                .expect("reads back")
                .coordinates(),
            AttemptCoordinates::after(2, earlier),
            "the retry coordinate that names the attempt this one follows survives"
        );
    }

    /// A reuse keyword this build does not record is refused naming the
    /// member, through the same reader every recorded outcome arrives by.
    #[test]
    fn an_unrecorded_reuse_keyword_is_refused_by_name() {
        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());
        let honest = encoded(waking.to_canonical_bytes());
        let start = honest.find("\"reuse\":\"").expect("the member is spelled") + 9;
        let end = start + honest[start..].find('"').expect("the value closes");
        let corrupted = format!("{}unrecorded{}", &honest[..start], &honest[end..]);
        let refused = Waking::decode(corrupted.as_bytes()).expect_err("refused");
        assert!(
            matches!(&refused, RecordDecodeError::UnreadableValue { member, .. } if member == "reuse"),
            "{refused:?}"
        );
    }

    /// The `hit` spelling is a value this vocabulary admits and this family
    /// never records: a substituted Activation runs no process, so a Waking
    /// recording one would be an authorization for an attempt that was decided
    /// not to happen. It is refused as its own kind rather than folded into
    /// "does not name anything", because the value does name something.
    #[test]
    fn a_waking_that_claims_a_reuse_hit_is_refused_by_name() {
        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());
        let honest = encoded(waking.to_canonical_bytes());
        let claimed = honest.replace(r#""reuse":"miss""#, r#""reuse":"hit""#);
        assert_eq!(
            Waking::decode(claimed.as_bytes()).expect_err("a Waking is an attempt that happened"),
            RecordDecodeError::ValueNotRecordedHere {
                member: "reuse".to_owned(),
                value: "hit".to_owned(),
            }
        );
        assert!(
            RecordDecodeError::ValueNotRecordedHere {
                member: "reuse".to_owned(),
                value: "hit".to_owned(),
            }
            .to_string()
            .contains("never records"),
        );
        assert_eq!(
            Waking::decode(
                honest
                    .replace(r#""reuse_policy":"never""#, r#""reuse_policy":"sometimes""#)
                    .as_bytes()
            )
            .expect_err("that is not a declared policy"),
            RecordDecodeError::UnreadableValue {
                member: "reuse_policy".to_owned(),
                value: "sometimes".to_owned(),
            }
        );
    }

    /// The contract a strong realization derived, recorded where a later
    /// Activation can read it back as a fact rather than recompute it.
    #[test]
    fn a_waking_records_the_contract_its_realization_identified() {
        let plan = planned();
        let key = crate::reuse_key::ReuseKey::of_recorded(
            &ContentDigest::compute(DigestDomain::ReuseKey, b"a contract").to_string(),
        )
        .expect("a contract digest is a key");
        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            WakingId::generate(),
            &plan,
            ReuseOutcome::Miss,
            Some(key),
            &any_obtained_runtime(),
            envelope(),
            SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        );
        assert_eq!(waking.reuse_key(), Some(key));
        assert_eq!(waking.policy(), giwri_grammar::ReusePolicy::Never);
        let rendered = encoded(waking.to_canonical_bytes());
        assert!(rendered.contains(&format!(r#""reuse_key":"{key}""#)));
        assert_eq!(
            Waking::decode(&waking.to_canonical_bytes()).expect("it reads back"),
            waking
        );
        assert_eq!(
            Waking::decode(
                rendered
                    .replace(&key.to_string(), "not a contract")
                    .as_bytes()
            )
            .expect_err("that is not a key"),
            RecordDecodeError::UnreadableValue {
                member: "reuse_key".to_owned(),
                value: "not a contract".to_owned(),
            }
        );
    }

    /// A resolution says what its values are the values *of*, and the two
    /// spellings are discriminable without a tag — which is what lets a body
    /// written before substitution existed decode with no migration.
    #[test]
    fn a_resolution_states_whether_it_was_attempted_or_substituted() {
        let plan = planned();
        let attempt = WakingId::generate();
        let attempted = ActivationResolution::of_candidates(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            attempt,
            &[candidate("report", b"an answer")],
        );
        assert_eq!(attempted.basis(), Basis::Waking(attempt));
        assert_eq!(attempted.basis().keyword(), "waking");
        assert_eq!(attempted.basis().waking(), Some(attempt));
        assert_eq!(attempted.basis().source(), None);
        assert_eq!(attempted.basis().to_string(), attempt.to_string());

        let substituted = ActivationResolution::of_substitution(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            attempted.id(),
            attempted.slots().to_vec(),
        );
        assert_eq!(substituted.basis(), Basis::Substitution(attempted.id()));
        assert_eq!(substituted.basis().keyword(), "substitution");
        assert_eq!(substituted.basis().waking(), None);
        assert_eq!(substituted.basis().source(), Some(attempted.id()));
        assert_eq!(
            substituted.referenced_values(),
            attempted.referenced_values(),
            "the values are the resolution, so they are copied rather than named"
        );
        assert_ne!(substituted.id(), attempted.id(), "a fresh current-run fact");
        assert!(format!("{:?}", substituted.basis()).contains("Substitution"));

        for resolution in [&attempted, &substituted] {
            let facts = ActivationResolutionFacts::decode(&resolution.to_canonical_bytes())
                .expect("a resolution projects");
            assert_eq!(facts.basis(), resolution.basis());
            assert_eq!(facts.id(), resolution.id());
            assert_eq!(
                facts.continuation(),
                None,
                "legacy resolutions remain readable"
            );
            assert_eq!(
                recorded_slot_values(&resolution.to_canonical_bytes()).expect("the values project"),
                vec![(name("report"), digest(b"an answer"))],
            );
        }

        let continuation = ExecutionContinuationId::generate();
        let owned = attempted.clone().in_continuation(continuation);
        let owned_bytes = owned.to_canonical_bytes();
        let owned_facts = ActivationResolutionFacts::decode(&owned_bytes)
            .expect("the owner survives the recovery projection");
        assert_eq!(owned.continuation(), Some(continuation));
        assert_eq!(owned_facts.continuation(), Some(continuation));
        let foreign_owner = RecordId::generate(RecordKind::Activation).to_string();
        let malformed_owner =
            encoded(owned_bytes).replace(&continuation.to_string(), &foreign_owner);
        assert_eq!(
            ActivationResolutionFacts::decode(malformed_owner.as_bytes())
                .expect_err("a malformed typed owner is refused"),
            RecordDecodeError::UnreadableValue {
                member: "continuation".to_owned(),
                value: foreign_owner,
            }
        );

        // A substitution basis naming a record of any other family is a claim
        // this build cannot honour.
        let elsewhere = RecordId::generate(RecordKind::Waking);
        let misdirected = encoded(substituted.to_canonical_bytes())
            .replace(&attempted.id().to_string(), &elsewhere.to_string());
        assert_eq!(
            ActivationResolutionFacts::decode(misdirected.as_bytes())
                .expect_err("a Waking record is not a resolution"),
            RecordDecodeError::UnreadableValue {
                member: "basis".to_owned(),
                value: elsewhere.to_string(),
            }
        );

        let unnamed = encoded(attempted.to_canonical_bytes()).replace(
            &format!(r#""{}""#, digest(b"an answer")),
            r#""not a value""#,
        );
        assert!(matches!(
            recorded_slot_values(unnamed.as_bytes()).expect_err("that is not a value"),
            RecordDecodeError::UnreadableValue { .. }
        ));
        let unshaped = encoded(attempted.to_canonical_bytes())
            .replace(&format!(r#""{}""#, digest(b"an answer")), "7");
        assert!(matches!(
            recorded_slot_values(unshaped.as_bytes()).expect_err("a value is a string"),
            RecordDecodeError::UnexpectedShape { .. }
        ));
        let unnamable =
            encoded(attempted.to_canonical_bytes()).replace(r#""report""#, r#""Not A Name""#);
        assert!(matches!(
            recorded_slot_values(unnamable.as_bytes()).expect_err("that is not a slot"),
            RecordDecodeError::UnreadableValue { .. }
        ));
        assert!(recorded_slot_values(b"{").is_err());
    }

    /// A resolution reached without any attempt has no place in a terminal
    /// group, and the widened refusal says which basis it found instead.
    #[test]
    fn a_terminal_group_refuses_a_fate_reached_by_substitution() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let admissions = WakingAdmissions::new();

        let plan = planned();
        let waking_id = WakingId::generate();
        let waking = waking_of(&plan, waking_id);
        record_waking(&store, &registry, &admissions, &waking, None)
            .expect("the Waking is authorized");

        let source = RecordId::generate(RecordKind::ActivationResolution);
        let fate = ActivationFate::Resolved(ActivationResolution::of_substitution(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            source,
            Vec::new(),
        ));
        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        let refused = record_terminal(&store, &registry, &admissions, &result, Some(&fate))
            .expect_err("a substitution is not this attempt's outcome");
        assert!(matches!(
            refused,
            ExecutionRecordError::Group(TerminalGroupError::DivergentBasis {
                result,
                basis: Basis::Substitution(named),
            }) if result == waking_id && named == source
        ));
        assert!(refused.to_string().contains(&source.to_string()));
    }

    /// A miss is only true of the attempt it authorized, so the two records
    /// become durable together or not at all.
    #[test]
    fn an_exact_miss_is_admitted_in_the_transaction_that_authorizes_its_attempt() {
        let store = store();
        let registry = MemoryRecordRegistry::new();

        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());
        let decision = crate::reuse_decision::ReuseDecision::new(
            plan.mint_record(RecordKind::ReuseDecision),
            plan.activation(),
            None,
            crate::reuse_decision::ReuseAnswer::Miss {
                reason: crate::reuse_decision::MissReason::WeakRuntimeIdentity,
            },
        );
        record_waking(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &waking,
            Some(&decision),
        )
        .expect("the launch-authorization group records");
        assert!(registry.lookup(waking.id()).expect("a lookup").is_some());
        assert!(registry.lookup(decision.id()).expect("a lookup").is_some());

        // A `never` Summon mints none: the resolved keyword plus the absence
        // of a decision is the whole explanation.
        let alone = waking_of(&planned(), WakingId::generate());
        record_waking(&store, &registry, &WakingAdmissions::new(), &alone, None)
            .expect("an attempt with nothing to explain records alone");
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::ReuseDecision))
                .expect("an enumeration")
                .len(),
            1,
            "exactly the one decision that had something to say"
        );
    }

    /// A body that is not the body a Waking writes is refused rather than
    /// interpreted generously: recovery that guessed at a member would be
    /// inventing the history it exists to read.
    #[test]
    fn a_waking_body_that_does_not_state_a_waking_is_refused() {
        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());
        let honest = encoded(waking.to_canonical_bytes());
        assert!(
            Waking::decode(honest.as_bytes()).is_ok(),
            "the unmodified body decodes, so each refusal below is about the change"
        );

        let refuse = |body: String| Waking::decode(body.as_bytes()).expect_err("refused");
        assert_eq!(
            refuse(honest.replace(r#""attempt_ordinal":0"#, r#""attempt_ordinal":3"#)),
            RecordDecodeError::MissingMember("previous_waking".to_owned()),
            "an attempt past the first that follows nothing is a body contradicting itself"
        );
        assert_eq!(
            refuse(honest.replace(
                r#""ambiguous_retry":"safe""#,
                r#""ambiguous_retry":"maybe""#
            )),
            RecordDecodeError::UnreadableValue {
                member: "ambiguous_retry".to_owned(),
                value: "maybe".to_owned(),
            },
            "the policy vocabulary is closed on the way in and on the way out"
        );
        assert_eq!(
            refuse(honest.replace(r#""kind":"create""#, r#""kind":"nope""#)),
            RecordDecodeError::UnreadableValue {
                member: "kind".to_owned(),
                value: "nope".to_owned(),
            }
        );
        assert_eq!(
            refuse(honest.replace(r#""wall_clock_ms":900000"#, r#""wall_clock_ms":-1"#)),
            RecordDecodeError::UnexpectedShape {
                member: "wall_clock_ms".to_owned(),
                expected: "a non-negative whole number",
            }
        );
        assert_eq!(
            refuse(honest.replace(
                r#""attempt_ordinal":0"#,
                r#""attempt_ordinal":9007199254740991"#
            )),
            RecordDecodeError::UnexpectedShape {
                member: "attempt_ordinal".to_owned(),
                expected: "an attempt ordinal",
            }
        );
        assert_eq!(
            refuse(honest.replace(r#""clock":"synchronized""#, r#""clock":"guessed""#)),
            RecordDecodeError::UnreadableValue {
                member: "clock".to_owned(),
                value: "guessed".to_owned(),
            }
        );

        let earlier = WakingId::generate();
        let retried = waking_of(
            &plan.clone().at(AttemptCoordinates::after(1, earlier)),
            WakingId::generate(),
        );
        let previous = encoded(retried.to_canonical_bytes());
        assert!(
            Waking::decode(previous.as_bytes()).is_ok(),
            "the retried body decodes before the predecessor identity is broken"
        );
        let broken = previous.replace(&earlier.to_string(), "not-a-waking");
        assert_eq!(
            Waking::decode(broken.as_bytes()).expect_err("refused"),
            RecordDecodeError::UnreadableValue {
                member: "previous_waking".to_owned(),
                value: "not-a-waking".to_owned(),
            }
        );

        // The mirror of the ordinal-3-follows-nothing case: an ordinal-0 body
        // that names a predecessor is equally self-contradictory, and must be
        // a decode error rather than reaching `AttemptCoordinates::after(0, ..)`.
        let contradictory = previous.replace(r#""attempt_ordinal":1"#, r#""attempt_ordinal":0"#);
        assert_eq!(
            Waking::decode(contradictory.as_bytes()).expect_err("refused"),
            RecordDecodeError::UnexpectedShape {
                member: "attempt_ordinal".to_owned(),
                expected: "a first attempt (ordinal 0) names no previous_waking",
            }
        );
    }

    /// The independent-record-family layout law, stated where it can regress.
    ///
    /// The Waking body grew the identity the payload observes, then its
    /// per-stream contract, then the declared reuse policy and the key its
    /// execution contract derives — so the Waking family, and only the Waking
    /// family, has advanced its own layout four times. A shared
    /// constant would have renumbered every sibling record in this crate for a
    /// change none of them made, which is exactly what
    /// `docs/gather-population-record-encoding.md` settled against. The
    /// observation identity is untouched by any of it: it is still the `UUIDv7`
    /// the Waking was minted as, and a body that names layout 1 is refused
    /// rather than read as though it were this one.
    #[test]
    fn only_the_waking_family_advanced_its_layout() {
        let plan = planned();
        let waking_id = WakingId::generate();
        let waking = waking_of(&plan, waking_id);
        assert_eq!(WAKING_RECORD_SCHEMA, 5);

        let rendered = encoded(waking.to_canonical_bytes());
        assert!(rendered.contains(r#""schema":5"#), "{rendered}");

        let candidates = vec![candidate("workspace", b"tree")];
        for (family, sibling) in [
            (
                "WakingResult",
                encoded(
                    result_of(
                        &plan,
                        waking_id,
                        TerminalClassification::resolved(),
                        candidates.clone(),
                    )
                    .to_canonical_bytes(),
                ),
            ),
            (
                "ActivationResolution",
                encoded(
                    ActivationResolution::of_candidates(
                        plan.mint_record(RecordKind::ActivationResolution),
                        plan.activation(),
                        waking_id,
                        &candidates,
                    )
                    .to_canonical_bytes(),
                ),
            ),
            (
                "TerminalDisposition",
                encoded(
                    TerminalDisposition::new(
                        plan.mint_record(RecordKind::TerminalDisposition),
                        plan.activation(),
                        Disposition::ExecutionFailed,
                    )
                    .to_canonical_bytes(),
                ),
            ),
        ] {
            assert!(
                sibling.contains(r#""schema":1"#),
                "{family} moved with a layout change it did not make: {sibling}"
            );
        }

        for superseded in [1, 2, 3, 4] {
            let older = rendered.replace(r#""schema":5"#, &format!(r#""schema":{superseded}"#));
            assert_eq!(
                Waking::decode(older.as_bytes())
                    .expect_err("a superseded development layout is refused, not migrated"),
                RecordDecodeError::UnsupportedSchema(i64::from(superseded)),
                "layout {superseded} must never be read as though it were this one"
            );
        }

        let decoded = Waking::decode(&waking.to_canonical_bytes()).expect("a Waking reads back");
        assert_eq!(decoded, waking);
        assert_eq!(decoded.waking(), waking_id);
        assert_eq!(decoded.id().kind(), RecordKind::Waking);
        assert_eq!(
            (decoded.effective_uid(), decoded.effective_gid()),
            SandboxKind::Unsandboxed.effective_identity(),
            "the recorded identity is the one that realization actually presents"
        );
    }

    /// A kernel-sandboxed Waking records the fixed engine invariant rather than
    /// anything read from the host it happened to run on.
    #[test]
    fn a_sandboxed_waking_records_the_fixed_payload_identity() {
        let plan = planned();
        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            WakingId::generate(),
            &plan,
            ReuseOutcome::Miss,
            None,
            &any_obtained_runtime(),
            envelope(),
            SandboxKind::LinuxNamespaces,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        );
        assert_eq!(
            (waking.effective_uid(), waking.effective_gid()),
            (
                giwri_sandbox::SANDBOX_PAYLOAD_UID,
                giwri_sandbox::SANDBOX_PAYLOAD_GID
            )
        );
        assert_ne!(
            waking.effective_uid(),
            0,
            "no payload observes construction root"
        );
        let rendered = encoded(waking.to_canonical_bytes());
        assert!(rendered.contains(r#""effective_gid":1000"#), "{rendered}");
        assert!(rendered.contains(r#""effective_uid":1000"#), "{rendered}");
    }

    #[test]
    fn a_waking_refuses_an_effective_identity_outside_u32() {
        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());
        let honest = encoded(waking.to_canonical_bytes());
        for (member, value, expected) in [
            ("effective_uid", waking.effective_uid(), "a uid"),
            ("effective_gid", waking.effective_gid(), "a gid"),
        ] {
            let malformed = honest.replace(
                &format!(r#""{member}":{value}"#),
                &format!(r#""{member}":4294967296"#),
            );
            assert_eq!(
                Waking::decode(malformed.as_bytes())
                    .expect_err("an out-of-range identity is refused"),
                RecordDecodeError::UnexpectedShape {
                    member: member.to_owned(),
                    expected,
                }
            );
        }
    }

    /// The two terminal families read back the facts the frontier is decided
    /// from: which attempt, which Activation, and what it came to.
    #[test]
    fn the_terminal_families_read_back_which_attempt_and_which_activation() {
        let plan = planned();
        let waking_id = WakingId::generate();
        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
            vec![candidate("workspace", b"tree")],
        );
        let facts =
            WakingResultFacts::decode(&result.to_canonical_bytes()).expect("the facts read back");
        assert_eq!(facts.id(), result.id());
        assert_eq!(facts.waking(), waking_id);
        assert_eq!(facts.activation(), plan.activation());
        assert_eq!(facts.disposition(), Disposition::ExecutionFailed);
        assert_eq!(facts.clone(), facts);
        assert!(format!("{facts:?}").contains("WakingResultFacts"));

        let resolution = ActivationResolution::of_candidates(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            waking_id,
            result.candidates(),
        );
        let resolved = ActivationResolutionFacts::decode(&resolution.to_canonical_bytes())
            .expect("the facts read back");
        assert_eq!(resolved.id(), resolution.id());
        assert_eq!(resolved.activation(), plan.activation());
        assert_eq!(resolved.basis(), Basis::Waking(waking_id));
        assert_eq!(resolved.clone(), resolved);
        assert!(format!("{resolved:?}").contains("ActivationResolutionFacts"));

        let truncated = encoded(result.to_canonical_bytes()).replace(
            r#""disposition":"execution_failed""#,
            r#""disposition":"invented""#,
        );
        assert_eq!(
            WakingResultFacts::decode(truncated.as_bytes()).expect_err("refused"),
            RecordDecodeError::UnreadableValue {
                member: "disposition".to_owned(),
                value: "invented".to_owned(),
            },
            "the closed disposition vocabulary is closed in both directions"
        );
        let refused = ActivationResolutionFacts::decode(b"{").expect_err("refused");
        assert!(
            refused.to_string().contains("not canonical JSON"),
            "bytes that are not one JSON document are refused rather than read as an empty \
             one: {refused}"
        );
    }

    /// The envelope states the process-visible contract and no physical
    /// mechanism, so moving where a value was materialized cannot perturb it.
    #[test]
    fn the_envelope_states_the_view_and_never_where_it_lives() {
        let scratch = crate::execution_view::Scratch::new();
        let store = store();
        let cache = MaterializationCache::with_mechanism(scratch.path(), CopyMechanism::Copying);
        let view = assemble(
            &ViewSpec::new([
                BoundScope::fresh(BindingKind::Create, view_path("/dist")),
                BoundScope::fresh(BindingKind::Scratch, view_path("/scratch")),
            ]),
            &store,
            &cache,
            &scratch.path().join("view"),
        )
        .unwrap();

        let summary = EnvelopeSummary::of_view(
            &view,
            NetworkAuthority::Granted,
            EffectiveResourceCeilings::sandboxed(Duration::from_secs(5)),
        );
        assert_eq!(summary.network(), NetworkAuthority::Granted);
        assert_eq!(summary.ceilings().wall_clock(), Duration::from_secs(5));
        assert_eq!(
            summary
                .scopes()
                .iter()
                .map(|scope| (scope.path().as_node(), scope.kind()))
                .collect::<Vec<_>>(),
            [
                ("/dist", BindingKind::Create),
                ("/scratch", BindingKind::Scratch)
            ]
        );

        let rendered = encoded(summary.to_canonical_value().to_canonical_bytes());
        assert!(
            !rendered.contains(&scratch.path().display().to_string()),
            "a host path in the envelope would make reuse identity depend on mechanism"
        );
        assert_eq!(
            rendered,
            concat!(
                r#"{"ceilings":{"core_file_bytes":0,"core_file_status":"enforced","#,
                r#""scratch_bytes":1073741824,"scratch_entries":65536,"#,
                r#""scratch_status":"enforced","wall_clock_ms":5000},"#,
                r#""network":"granted","scope":"#,
                r#"[{"kind":"create","path":"/dist"},{"kind":"scratch","path":"/scratch"}],"#,
                r#""stderr":{"mode":"uncaptured"},"stdout":{"mode":"uncaptured"}}"#
            )
        );
        assert!(format!("{summary:?}").contains("EnvelopeSummary"));
        assert_eq!(summary.clone(), summary);
    }

    #[test]
    fn a_waking_result_carries_the_terminal_fact_of_one_attempt() {
        let plan = planned();
        let waking_id = WakingId::generate();
        let result = WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            waking_id,
            plan.activation(),
            TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
            vec![
                candidate("workspace", b"tree"),
                SlotObservation::unsatisfied_by(name("report"), SlotFailure::Missing),
            ],
            StdioFacts::undrained(),
            EvidenceRetention::Always,
            vec![HarvestedValue {
                scope: view_path("/dist"),
                path: view_path("/dist/one.txt"),
                change: HarvestedChange::Added {
                    kind: TreeEntryKind::File,
                    value: Some(digest(b"one")),
                },
            }],
            CleanupOutcome::Removed,
            SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Unknown),
            ObservationDuration::from_millis(9_000),
        );

        let rendered = encoded(result.to_canonical_bytes());
        for expected in [
            r#""disposition":"execution_failed""#,
            r#""disposition_detail":{"code":"nonzero_exit","terminal_evidence":{"exit_code":3}}"#,
            r#""outcome":{"detail":3,"kind":"exited"}"#,
            r#""elapsed_ms":9000"#,
            r#""cleanup":{"outcome":"removed"}"#,
            r#""retention":"always""#,
            r#""observed_at":{"clock":"unknown","utc_ms":1724700009000}"#,
            r#""report":{"unsatisfied":"missing"}"#,
            r#""schema":1"#,
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected} in {rendered}"
            );
        }
        assert!(
            rendered.contains(&format!(r#""value":"{}""#, digest(b"one"))),
            "harvested evidence names the immutable value it preserved"
        );

        assert_eq!(result.waking(), waking_id);
        assert_eq!(result.activation(), plan.activation());
        assert_eq!(result.candidates().len(), 2);
        assert_eq!(result.harvested().len(), 1);
        assert_eq!(result.cleanup(), &CleanupOutcome::Removed);
        assert_eq!(result.elapsed().elapsed_ms(), 9_000);
        assert_eq!(result.outcome().to_string(), "exited 3");
        assert_eq!(
            result.referenced_values(),
            [digest(b"tree"), digest(b"one")],
            "every value the body names is one the terminal group must find preserved"
        );
        assert!(format!("{result:?}").contains("WakingResult"));
        assert_eq!(result.clone(), result);
    }

    #[test]
    fn an_activation_resolution_exposes_only_the_slots_that_were_satisfied() {
        let plan = planned();
        let waking_id = WakingId::generate();
        let candidates = vec![
            candidate("workspace", b"tree"),
            SlotObservation::unsatisfied_by(name("report"), SlotFailure::Missing),
        ];
        let resolution = ActivationResolution::of_candidates(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            waking_id,
            &candidates,
        );

        assert_eq!(resolution.slots().len(), 1);
        assert_eq!(resolution.value(&name("workspace")), Some(digest(b"tree")));
        assert_eq!(
            resolution.value(&name("report")),
            None,
            "an unsatisfied slot supplies no downstream value"
        );
        assert_eq!(resolution.basis(), Basis::Waking(waking_id));
        assert_eq!(resolution.activation(), plan.activation());
        assert_eq!(resolution.referenced_values(), [digest(b"tree")]);

        let rendered = encoded(resolution.to_canonical_bytes());
        assert!(rendered.contains(&format!(r#""basis":"{waking_id}""#)));
        assert!(rendered.contains(&format!(r#""slot":{{"workspace":"{}"}}"#, digest(b"tree"))));
        assert!(format!("{resolution:?}").contains("ActivationResolution"));
        assert_eq!(resolution.clone(), resolution);
    }

    /// The launch-authorization boundary admits one identity and no other, so
    /// there is no separate durable launch event to be out of step with it.
    #[test]
    fn recording_a_waking_admits_exactly_that_one_identity() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());

        let finalized =
            record_waking(&store, &registry, &WakingAdmissions::new(), &waking, None).unwrap();
        assert_eq!(finalized.len(), 1);
        assert_eq!(finalized.admitted()[0].id(), waking.id());
        assert_eq!(
            registry.enumerate(None).unwrap().len(),
            1,
            "no second record stands beside the Waking as its authorization"
        );
        assert!(store.contains(&finalized.admitted()[0].digest()).unwrap());
        assert!(registry.lookup(waking.id()).unwrap().is_some());
    }

    /// The index answers for what one executor admitted, the scan answers for
    /// everything else, and both answer the same.
    ///
    /// The index is a cache of a question storage can always answer, so the
    /// specimen is that the two paths agree — an attempt admitted through a
    /// shared index authorizes its terminal, and the identical attempt with a
    /// fresh index authorizes it too, through the enumeration.
    #[test]
    fn a_terminal_is_authorized_from_the_index_and_from_the_scan_alike() {
        for admissions in [WakingAdmissions::new(), WakingAdmissions::new()] {
            let store = store();
            let registry = MemoryRecordRegistry::new();
            let plan = planned();
            let waking_id = WakingId::generate();
            record_waking(
                &store,
                &registry,
                &admissions,
                &waking_of(&plan, waking_id),
                None,
            )
            .expect("the Waking is authorized");

            // The second pass asks with an index that never saw the admission,
            // which is what a restarted engine has.
            let asking = WakingAdmissions::new();
            let result = result_of(
                &plan,
                waking_id,
                TerminalClassification::resolved(),
                Vec::new(),
            );
            record_terminal(&store, &registry, &asking, &result, None)
                .expect("the scan finds what the index did not remember");

            let again = result_of(
                &plan,
                WakingId::generate(),
                TerminalClassification::resolved(),
                Vec::new(),
            );
            record_terminal(&store, &registry, &admissions, &again, None)
                .expect_err("an attempt nothing admitted is refused, index or no index");
        }
    }

    /// An index entry naming a record the registry no longer has is a stale
    /// shortcut, not an answer: the enumeration runs and finds the truth.
    ///
    /// It cannot be reached by removing a record — nothing removes one — so it
    /// is reached the only way it can be, by remembering an identity that was
    /// never admitted at all.
    #[test]
    fn an_index_entry_storage_does_not_know_falls_back_to_the_scan() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();
        let waking = waking_of(&plan, waking_id);

        let admissions = WakingAdmissions::new();
        admissions.remember(waking_id, RecordId::generate(RecordKind::Waking));
        record_waking(&store, &registry, &WakingAdmissions::new(), &waking, None)
            .expect("the Waking is authorized");
        // The stale entry stands, because `record_waking` was given another
        // index and overwrote nothing.
        assert_ne!(admissions.record_for(waking_id), Some(waking.id()));

        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        record_terminal(&store, &registry, &admissions, &result, None)
            .expect("a stale shortcut costs a scan and never an answer");
    }

    /// The three groups the lifecycle can record, and the distinction that
    /// makes them three rather than one.
    #[test]
    fn a_terminal_group_records_the_attempt_and_the_activations_fate_together() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();
        let admissions = WakingAdmissions::new();
        store.preserve(DigestDomain::FileContent, b"tree").unwrap();
        record_waking(
            &store,
            &registry,
            &admissions,
            &waking_of(&plan, waking_id),
            None,
        )
        .unwrap();

        let resolved = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            vec![candidate("workspace", b"tree")],
        );
        let fate = ActivationFate::Resolved(ActivationResolution::of_candidates(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            waking_id,
            resolved.candidates(),
        ));
        let finalized =
            record_terminal(&store, &registry, &admissions, &resolved, Some(&fate)).unwrap();
        assert_eq!(finalized.len(), 2);
        assert_eq!(fate.disposition(), Disposition::Resolved);
        assert_eq!(fate.activation(), plan.activation());
        assert!(registry.lookup(fate.id()).unwrap().is_some());
        assert!(format!("{fate:?}").contains("Resolved"));
        let resolution = fate
            .resolution()
            .expect("a resolved fate carries the values it resolved");
        assert_eq!(fate.id(), resolution.id());
        assert_eq!(fate.domain(), ActivationResolution::DOMAIN);
        assert_eq!(fate.to_canonical_bytes(), resolution.to_canonical_bytes());

        // A failed attempt that settles its Activation records a terminal
        // disposition instead, which carries no semantic value.
        let failed_plan = planned();
        let failed_waking = WakingId::generate();
        record_waking(
            &store,
            &registry,
            &admissions,
            &waking_of(&failed_plan, failed_waking),
            None,
        )
        .unwrap();
        let failed = result_of(
            &failed_plan,
            failed_waking,
            TerminalClassification::detailed(DispositionDetail::timeout()),
            Vec::new(),
        );
        let terminal = ActivationFate::Terminal(TerminalDisposition::new(
            failed_plan.mint_record(RecordKind::TerminalDisposition),
            failed_plan.activation(),
            Disposition::ExecutionFailed,
        ));
        assert_eq!(
            record_terminal(&store, &registry, &admissions, &failed, Some(&terminal))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(terminal.disposition(), Disposition::ExecutionFailed);
        assert_eq!(terminal.activation(), failed_plan.activation());
        assert_eq!(
            terminal.resolution(),
            None,
            "a terminal disposition carries no semantic value for anything downstream"
        );
        assert_eq!(terminal.domain(), TerminalDisposition::DOMAIN);
        assert!(!terminal.to_canonical_bytes().is_empty());
    }

    /// The third group, which is not a group at all: a retryable failure
    /// records alone, and the Activation stays unresolved on purpose.
    #[test]
    fn a_retryable_failure_records_alone_and_leaves_the_activation_unresolved() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let admissions = WakingAdmissions::new();
        let retryable_plan = planned();
        let retryable_waking = WakingId::generate();
        record_waking(
            &store,
            &registry,
            &admissions,
            &waking_of(&retryable_plan, retryable_waking),
            None,
        )
        .unwrap();
        let retryable = result_of(
            &retryable_plan,
            retryable_waking,
            TerminalClassification::detailed(DispositionDetail::spawn_failed()),
            Vec::new(),
        );
        let alone = record_terminal(&store, &registry, &admissions, &retryable, None).unwrap();
        assert_eq!(alone.len(), 1);
        assert_eq!(alone.admitted()[0].id(), retryable.id());
        assert!(
            registry
                .enumerate(Some(RecordKind::ActivationResolution))
                .unwrap()
                .is_empty(),
            "a retryable failure resolves nothing"
        );
    }

    /// Every pairing in which the attempt fact and the Activation fact would
    /// disagree, refused before anything is preserved.
    #[test]
    fn a_group_whose_records_disagree_is_refused_and_preserves_nothing() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();
        let other_activation = ActivationId::generate();
        let other_waking = WakingId::generate();
        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );

        let cases = [
            (
                ActivationFate::Terminal(TerminalDisposition::new(
                    plan.mint_record(RecordKind::TerminalDisposition),
                    other_activation,
                    Disposition::Resolved,
                )),
                TerminalGroupError::DivergentActivation {
                    result: plan.activation(),
                    fate: other_activation,
                },
            ),
            (
                ActivationFate::Terminal(TerminalDisposition::new(
                    plan.mint_record(RecordKind::TerminalDisposition),
                    plan.activation(),
                    Disposition::ContractFailed,
                )),
                TerminalGroupError::DivergentDisposition {
                    classified: Disposition::Resolved,
                    fate: Disposition::ContractFailed,
                },
            ),
            (
                ActivationFate::Resolved(ActivationResolution::new(
                    plan.mint_record(RecordKind::ActivationResolution),
                    plan.activation(),
                    Basis::Waking(other_waking),
                    Vec::new(),
                )),
                TerminalGroupError::DivergentBasis {
                    result: waking_id,
                    basis: Basis::Waking(other_waking),
                },
            ),
        ];

        for (fate, expected) in cases {
            let error = record_terminal(
                &store,
                &registry,
                &WakingAdmissions::new(),
                &result,
                Some(&fate),
            )
            .expect_err("the records do not describe one fact");
            assert!(
                matches!(&error, ExecutionRecordError::Group(group) if group == &expected),
                "a disagreement is not a storage failure: {error}"
            );
            assert_eq!(error.to_string(), expected.to_string());
            assert!(std::error::Error::source(&error).is_some());
        }

        assert!(
            registry.is_empty(),
            "a refused group is decided before anything is recorded"
        );
    }

    /// All-or-nothing across an interruption: the transaction is stopped at a
    /// named boundary and the reopened registry exposes neither record.
    #[test]
    fn an_interrupted_terminal_group_leaves_neither_record_authoritative() {
        let store = store();
        // The authorizing Waking's own transaction crosses the same boundary,
        // so the observer lets that first one through and stops the terminal.
        let observer = StopOnce::at_after(RegistryFailPoint::BeforeFinalizationBarrier, 1);
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer));
        let plan = planned();
        let waking_id = WakingId::generate();
        let admissions = WakingAdmissions::new();
        store.preserve(DigestDomain::FileContent, b"tree").unwrap();
        record_waking(
            &store,
            &registry,
            &admissions,
            &waking_of(&plan, waking_id),
            None,
        )
        .unwrap();

        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            vec![candidate("workspace", b"tree")],
        );
        let fate = ActivationFate::Resolved(ActivationResolution::of_candidates(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            waking_id,
            result.candidates(),
        ));

        let interrupted = record_terminal(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &result,
            Some(&fate),
        )
        .expect_err("the transaction was stopped before its barrier");
        assert!(matches!(interrupted, ExecutionRecordError::Storage(_)));

        assert!(registry.lookup(result.id()).unwrap().is_none());
        assert!(
            registry.lookup(fate.id()).unwrap().is_none(),
            "half a terminal group is never authoritative"
        );
        assert_eq!(
            registry.enumerate(None).unwrap().len(),
            1,
            "only the authorizing Waking stands; the interrupted terminal recorded nothing"
        );

        // CAS residue from the abandoned attempt proves nothing was recorded,
        // and the same group succeeds whole once the interruption is spent.
        assert!(store.contains(&digest(b"tree")).unwrap());
        assert_eq!(
            record_terminal(
                &store,
                &registry,
                &WakingAdmissions::new(),
                &result,
                Some(&fate)
            )
            .unwrap()
            .len(),
            2
        );
        assert!(registry.lookup(result.id()).unwrap().is_some());
        assert!(registry.lookup(fate.id()).unwrap().is_some());
    }

    /// A terminal fact must be authorized: no admitted Waking naming the
    /// attempt means the result is forged history, and an admitted Waking for
    /// a different Activation is misattribution. Both are refused before the
    /// terminal can become authoritative.
    #[test]
    fn record_terminal_refuses_a_terminal_without_a_matching_authorized_waking() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();

        // No Waking admitted at all: unauthorized.
        let orphan = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        let refused = record_terminal(&store, &registry, &WakingAdmissions::new(), &orphan, None)
            .expect_err("no admitted Waking authorizes this attempt");
        assert!(matches!(
            refused,
            ExecutionRecordError::Group(TerminalGroupError::UnauthorizedAttempt { attempt })
                if attempt == waking_id
        ));
        assert!(
            refused
                .to_string()
                .contains("no admitted Waking authorizes")
        );
        assert!(registry.is_empty());

        // A Waking is admitted for this attempt, but for a different
        // Activation than the result attributes it to: misattribution.
        record_waking(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &waking_of(&plan, waking_id),
            None,
        )
        .unwrap();
        let other_activation = planned();
        let misattributed = result_of(
            &other_activation,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        let refused = record_terminal(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &misattributed,
            None,
        )
        .expect_err("the authorizing Waking is for another Activation");
        assert!(matches!(
            refused,
            ExecutionRecordError::Group(TerminalGroupError::MisauthorizedActivation {
                attempt,
                authorized,
                claimed,
            }) if attempt == waking_id
                && authorized == plan.activation()
                && claimed == other_activation.activation()
        ));
        assert!(refused.to_string().contains("was authorized for"));

        // The authorized, correctly attributed terminal records.
        let authorized = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        assert!(
            record_terminal(
                &store,
                &registry,
                &WakingAdmissions::new(),
                &authorized,
                None
            )
            .is_ok()
        );
    }

    /// A `Waking` record whose body will not decode stops the authorization
    /// read rather than being skipped: a body the engine cannot read is not a
    /// body it may treat as absent when deciding whether an attempt was
    /// authorized.
    #[test]
    fn an_undecodable_waking_record_stops_terminal_authorization() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();

        // A body preserved under a Waking identity that is not a Waking record.
        let preserved = store
            .preserve(Waking::DOMAIN, b"not a canonical waking body")
            .expect("preserves the residue");
        let mut transaction = registry.begin().expect("a transaction");
        transaction
            .admit(RecordId::generate(RecordKind::Waking), preserved)
            .expect("staged");
        transaction.finalize().expect("finalized");

        let result = result_of(
            &plan,
            WakingId::generate(),
            TerminalClassification::resolved(),
            Vec::new(),
        );
        let refused = record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None)
            .expect_err("an unreadable Waking record cannot be read past");
        assert!(matches!(refused, ExecutionRecordError::Storage(_)));
        assert!(std::error::Error::source(&refused).is_some());
    }

    /// A valid `Waking` body admitted under a different record identity is not
    /// authorization: [`record_waking`] admits a body under the identity the
    /// body itself states, so a registry key pointing at a body that states
    /// another identity is corrupted or forged authority, refused rather than
    /// read past.
    #[test]
    fn a_waking_admitted_under_a_foreign_identity_authorizes_nothing() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();
        let waking = waking_of(&plan, waking_id);

        // The body is a Waking that decodes, but the admission names it by a
        // different identity than the one the body states.
        let preserved = store
            .preserve(Waking::DOMAIN, &waking.to_canonical_bytes())
            .expect("preserves the body");
        let foreign = RecordId::generate(RecordKind::Waking);
        let mut transaction = registry.begin().expect("a transaction");
        transaction.admit(foreign, preserved).expect("staged");
        transaction.finalize().expect("finalized");

        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        let refused = record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None)
            .expect_err("a misadmitted Waking body authorizes nothing");
        assert!(matches!(
            &refused,
            ExecutionRecordError::Storage(error)
                if matches!(error.kind(), giwri_store::StoreErrorKind::RecordIdentityConflict)
        ));
        assert!(refused.to_string().contains(&foreign.to_string()));
        assert!(refused.to_string().contains(&waking.id().to_string()));
        assert!(
            registry.lookup(result.id()).unwrap().is_none(),
            "the refused terminal recorded nothing"
        );

        // The honest admission — the same body under the identity it states —
        // still authorizes the same terminal fact.
        let honest = MemoryRecordRegistry::new();
        record_waking(&store, &honest, &WakingAdmissions::new(), &waking, None).unwrap();
        assert!(record_terminal(&store, &honest, &WakingAdmissions::new(), &result, None).is_ok());
    }

    /// The containment law covers the fate too: a hand-built resolution naming
    /// a value the store cannot provide is refused before anything is
    /// admitted, exactly as a result body naming one is.
    #[test]
    fn a_resolution_referencing_unpreserved_content_never_finalizes() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();
        record_waking(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &waking_of(&plan, waking_id),
            None,
        )
        .unwrap();

        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        let fate = ActivationFate::Resolved(ActivationResolution::new(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            Basis::Waking(waking_id),
            vec![SlotCandidate::new(
                name("workspace"),
                giwri_grammar::SlotKind::File,
                digest(b"never preserved"),
            )],
        ));

        let error = record_terminal(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &result,
            Some(&fate),
        )
        .expect_err("the resolution names a value the store cannot provide");
        assert!(matches!(
            &error,
            ExecutionRecordError::Storage(storage)
                if matches!(storage.kind(), giwri_store::StoreErrorKind::MissingContent)
        ));
        assert!(registry.lookup(fate.id()).unwrap().is_none());
        assert_eq!(
            registry.enumerate(None).unwrap().len(),
            1,
            "only the authorizing Waking stands; the refused group recorded nothing"
        );

        store
            .preserve(DigestDomain::FileContent, b"never preserved")
            .unwrap();
        assert!(
            record_terminal(
                &store,
                &registry,
                &WakingAdmissions::new(),
                &result,
                Some(&fate)
            )
            .is_ok()
        );
    }

    /// A body may never become authoritative naming content the store cannot
    /// provide, so the group refuses rather than recording a dangling
    /// reference.
    #[test]
    fn a_group_referencing_unpreserved_content_never_finalizes() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();
        record_waking(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &waking_of(&plan, waking_id),
            None,
        )
        .unwrap();
        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            vec![candidate("workspace", b"never preserved")],
        );

        let error = record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None)
            .expect_err("the referenced value was never preserved");
        assert!(matches!(error, ExecutionRecordError::Storage(_)));
        assert!(
            std::error::Error::source(&error).is_some(),
            "a storage refusal carries what the store said"
        );
        assert!(error.to_string().contains("no preserved value"));
        assert_eq!(
            registry.enumerate(None).unwrap().len(),
            1,
            "only the authorizing Waking stands; the refused terminal recorded nothing"
        );
        assert!(registry.lookup(result.id()).unwrap().is_none());

        store
            .preserve(DigestDomain::FileContent, b"never preserved")
            .unwrap();
        assert!(
            record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None).is_ok()
        );
    }

    /// A Waking whose authorization did not finalize is not authoritative, and
    /// a caller that sees this must not spawn anything.
    #[test]
    fn a_waking_whose_authorization_is_interrupted_never_becomes_authoritative() {
        let store = store();
        let observer = StopOnce::at(RegistryFailPoint::MidTransaction);
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer));
        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());

        let error = record_waking(&store, &registry, &WakingAdmissions::new(), &waking, None)
            .expect_err("the admission was stopped mid transaction");
        assert!(matches!(error, ExecutionRecordError::Storage(_)));
        assert!(registry.lookup(waking.id()).unwrap().is_none());
        assert!(registry.is_empty());
    }

    /// The scratch guarantee under the harshest retention there is: eligible
    /// state is retained for every disposition and scratch is still absent,
    /// because nothing here can reach it to exclude it.
    #[test]
    fn scratch_never_enters_the_candidate_set_even_under_maximal_retention() {
        let scratch_dir = crate::execution_view::Scratch::new();
        let store = store();
        let cache =
            MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);

        let inherited = store.preserve(DigestDomain::FileContent, b"input").unwrap();
        let tree = store
            .preserve_tree(
                &TreeRecord::new([TreeEntry::new(
                    "source.txt",
                    TreeEntryKind::File,
                    inherited.digest(),
                )
                .unwrap()])
                .unwrap(),
                &[inherited],
            )
            .unwrap();

        let root = scratch_dir.path().join("view");
        let view = assemble(
            &ViewSpec::new([
                BoundScope::inheriting(
                    BindingKind::Read,
                    view_path("/input"),
                    MaterializationSource::Tree(tree.digest()),
                ),
                BoundScope::fresh(BindingKind::Create, view_path("/dist")),
                BoundScope::fresh(BindingKind::Scratch, view_path("/dist/tmp")),
            ]),
            &store,
            &cache,
            &root,
        )
        .unwrap();

        // A Waking writes an output, and also writes to scratch nested inside
        // the very scope being harvested.
        fs::write(root.join("dist/report.txt"), b"the report").unwrap();
        fs::write(root.join("dist/tmp/huge.bin"), b"disposable").unwrap();

        assert!(
            EvidenceRetention::Always.retains(Disposition::ExecutionFailed),
            "the retention under test must actually retain, or this proves nothing"
        );
        let harvested = harvest_evidence(&store, &view).unwrap();

        let paths: Vec<&str> = harvested
            .iter()
            .map(|value| value.path().as_node())
            .collect();
        assert_eq!(paths, ["/dist/report.txt"]);
        assert!(
            !store.contains(&digest(b"disposable")).unwrap(),
            "scratch bytes are never preserved, whatever the outcome or the policy"
        );
        assert_eq!(
            harvested[0].change(),
            &HarvestedChange::Added {
                kind: TreeEntryKind::File,
                value: Some(digest(b"the report")),
            }
        );
        assert!(store.contains(&digest(b"the report")).unwrap());
        assert_eq!(harvested[0].scope().as_node(), "/dist");
        assert!(format!("{:?}", harvested[0]).contains("HarvestedValue"));
    }

    /// Every difference an `edit` scope can carry, preserved and stated
    /// against the base the scope was initialized with — and `read` content
    /// left alone, because it is input rather than product.
    #[test]
    fn every_kind_of_difference_is_harvested_against_the_state_it_started_from() {
        let scratch_dir = crate::execution_view::Scratch::new();
        let store = store();
        let cache =
            MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);

        let kept = store.preserve(DigestDomain::FileContent, b"kept").unwrap();
        let changed = store
            .preserve(DigestDomain::FileContent, b"before")
            .unwrap();
        let doomed = store
            .preserve(DigestDomain::FileContent, b"doomed")
            .unwrap();
        let tree = store
            .preserve_tree(
                &TreeRecord::new([
                    TreeEntry::new("changed.txt", TreeEntryKind::File, changed.digest()).unwrap(),
                    TreeEntry::new("doomed.txt", TreeEntryKind::File, doomed.digest()).unwrap(),
                    TreeEntry::new("kept.txt", TreeEntryKind::File, kept.digest()).unwrap(),
                ])
                .unwrap(),
                &[changed, doomed, kept],
            )
            .unwrap();

        let root = scratch_dir.path().join("view");
        let view = assemble(
            &ViewSpec::new([BoundScope::inheriting(
                BindingKind::Edit,
                view_path("/work"),
                MaterializationSource::Tree(tree.digest()),
            )]),
            &store,
            &cache,
            &root,
        )
        .unwrap();

        fs::write(root.join("work/changed.txt"), b"after").unwrap();
        fs::remove_file(root.join("work/doomed.txt")).unwrap();
        fs::create_dir(root.join("work/added")).unwrap();
        fs::write(root.join("work/added/new.txt"), b"new").unwrap();
        std::os::unix::fs::symlink("new.txt", root.join("work/added/link")).unwrap();

        let harvested = harvest_evidence(&store, &view).unwrap();
        let by_path: BTreeMap<&str, &HarvestedChange> = harvested
            .iter()
            .map(|value| (value.path().as_node(), value.change()))
            .collect();

        assert_eq!(
            by_path["/work/changed.txt"],
            &HarvestedChange::Modified {
                kind: TreeEntryKind::File,
                value: Some(digest(b"after")),
            }
        );
        assert_eq!(by_path["/work/doomed.txt"], &HarvestedChange::Removed);
        assert_eq!(
            by_path["/work/added"],
            &HarvestedChange::Added {
                kind: TreeEntryKind::Directory,
                value: None,
            },
            "a directory is a difference with no content of its own"
        );
        assert_eq!(
            by_path["/work/added/new.txt"],
            &HarvestedChange::Added {
                kind: TreeEntryKind::File,
                value: Some(digest(b"new")),
            }
        );
        assert_eq!(
            by_path["/work/added/link"],
            &HarvestedChange::Added {
                kind: TreeEntryKind::Symlink,
                value: Some(digest(b"new.txt")),
            },
            "a symlink is preserved as its raw unresolved target"
        );
        assert!(
            !by_path.contains_key("/work/kept.txt"),
            "unchanged inherited content is not something the Waking produced"
        );

        assert!(store.contains(&digest(b"after")).unwrap());
        assert!(store.contains(&digest(b"new")).unwrap());
        assert_eq!(HarvestedChange::Removed.value(), None);
        assert_eq!(HarvestedChange::Removed.keyword(), "removed");
        assert_eq!(by_path["/work/added/new.txt"].keyword(), "added");
        assert_eq!(by_path["/work/changed.txt"].keyword(), "modified");
    }

    /// A harvested entry that is no longer there when its content is preserved
    /// is the engine failing to observe, not a difference it may quietly omit.
    #[test]
    fn an_entry_that_cannot_be_read_while_harvesting_is_reported_rather_than_skipped() {
        let scratch_dir = crate::execution_view::Scratch::new();
        let store = store();
        let cache =
            MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);
        let root = scratch_dir.path().join("view");
        let view = assemble(
            &ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
            &store,
            &cache,
            &root,
        )
        .unwrap();

        fs::write(root.join("dist/present.txt"), b"present").unwrap();
        assert!(
            preserve_leaf(&store, &view, &view_path("/dist/present.txt")).is_ok(),
            "an entry that is there is preserved, or this proves nothing"
        );

        let error = preserve_leaf(&store, &view, &view_path("/dist/absent.txt"))
            .expect_err("the entry is not there");
        assert!(
            matches!(error, HarvestEvidenceError::Unreadable { .. }),
            "an entry that cannot be read is the engine's failure: {error}"
        );
        assert!(
            error
                .to_string()
                .starts_with("/dist/absent.txt could not be read for harvesting"),
            "and the report names the entry"
        );
    }

    /// A `read` scope has no harvest root at all, so its content cannot be
    /// re-preserved merely for having appeared in a view.
    #[test]
    fn read_content_is_never_harvested_however_much_of_it_a_view_holds() {
        let scratch_dir = crate::execution_view::Scratch::new();
        let store = store();
        let cache =
            MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);

        let input = store.preserve(DigestDomain::FileContent, b"input").unwrap();
        let tree = store
            .preserve_tree(
                &TreeRecord::new([TreeEntry::new(
                    "source.txt",
                    TreeEntryKind::File,
                    input.digest(),
                )
                .unwrap()])
                .unwrap(),
                &[input],
            )
            .unwrap();

        let view = assemble(
            &ViewSpec::new([BoundScope::inheriting(
                BindingKind::Read,
                view_path("/input"),
                MaterializationSource::Tree(tree.digest()),
            )]),
            &store,
            &cache,
            &scratch_dir.path().join("view"),
        )
        .unwrap();

        assert!(
            view.harvest_roots().is_empty(),
            "a read scope is input, and has no persistence-eligible root at all"
        );
        assert!(harvest_evidence(&store, &view).unwrap().is_empty());
    }

    #[test]
    fn retention_decides_which_outcomes_keep_their_eligible_state() {
        for disposition in Disposition::ALL {
            let key = disposition.key();
            assert!(EvidenceRetention::Always.retains(disposition), "for {key}");
            assert_eq!(
                EvidenceRetention::OnlyWhenResolved.retains(disposition),
                disposition == Disposition::Resolved,
                "for {key}"
            );
        }
        assert_eq!(EvidenceRetention::default(), EvidenceRetention::Always);
        assert_eq!(EvidenceRetention::Always.keyword(), "always");
        assert_eq!(
            EvidenceRetention::OnlyWhenResolved.keyword(),
            "only_when_resolved"
        );
    }

    #[test]
    fn a_cleanup_outcome_is_recorded_whatever_it_was() {
        let cases = [
            (
                CleanupOutcome::Removed,
                "removed",
                r#"{"outcome":"removed"}"#,
            ),
            (
                CleanupOutcome::Retained,
                "retained",
                r#"{"outcome":"retained"}"#,
            ),
            (
                CleanupOutcome::Failed("/views/w0: permission denied".to_owned()),
                "failed",
                r#"{"detail":"/views/w0: permission denied","outcome":"failed"}"#,
            ),
        ];
        for (outcome, keyword, encoding) in cases {
            assert_eq!(outcome.keyword(), keyword);
            assert_eq!(
                encoded(outcome.to_canonical_value().to_canonical_bytes()),
                encoding
            );
        }
        assert_eq!(CleanupOutcome::Removed.to_string(), "removed");
        assert_eq!(CleanupOutcome::Retained.to_string(), "retained");
        assert_eq!(
            CleanupOutcome::Failed("busy".to_owned()).to_string(),
            "failed: busy"
        );
    }

    #[test]
    fn a_harvest_that_cannot_be_performed_is_infrastructure_rather_than_an_outcome() {
        let unobservable = HarvestEvidenceError::from(HarvestError::Unreadable {
            scope: view_path("/dist"),
            source: io::Error::other("gone"),
        });
        assert!(unobservable.to_string().contains("could not be observed"));
        assert!(std::error::Error::source(&unobservable).is_some());

        let unreadable = HarvestEvidenceError::Unreadable {
            path: view_path("/dist/one.txt"),
            source: io::Error::other("gone"),
        };
        assert!(
            unreadable
                .to_string()
                .contains("could not be read for harvesting")
        );
        assert!(std::error::Error::source(&unreadable).is_some());

        let storage = HarvestEvidenceError::from(StoreError::new(
            "a-content-identity",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        assert!(storage.to_string().contains("could not be preserved"));
        assert!(std::error::Error::source(&storage).is_some());
    }

    /// A duration too large to state in milliseconds saturates rather than
    /// leaving the record unable to say anything about it.
    #[test]
    fn an_unrepresentable_duration_saturates_rather_than_refusing_to_be_recorded() {
        let ceiling = "9007199254740991".to_owned();
        assert_eq!(
            encoded(milliseconds(u128::MAX).to_canonical_bytes()),
            ceiling
        );
        assert_eq!(
            encoded(
                elapsed_millis(ObservationDuration::from_millis(u64::MAX)).to_canonical_bytes()
            ),
            ceiling
        );
        assert_eq!(
            encoded(milliseconds(7).to_canonical_bytes()),
            "7",
            "an ordinary interval is stated exactly"
        );
        assert_eq!(
            encoded(
                elapsed_millis(ObservationDuration::from_millis(9_007_199_254_740_991))
                    .to_canonical_bytes()
            ),
            ceiling,
            "the largest exactly representable count is itself, not a clamp of something else"
        );
    }

    /// §9.1's record-encoding consequence, stated as the test that keeps it
    /// honest: the body names the successful `RuntimeResolutionResult` this
    /// attempt used and explains where each effective environment variable came
    /// from — and the Waking's own historical identity is still the `UUIDv7` it
    /// was minted as, unchanged by any of it.
    #[test]
    fn a_waking_body_names_the_runtime_result_it_used_without_changing_its_identity() {
        let plan = planned();
        let waking_id = WakingId::generate();
        let result = RecordId::generate(RecordKind::RuntimeResolutionResult);
        let environment = EffectiveEnvironment::compose(
            &BTreeMap::from([("PATH".to_owned(), "/bin".to_owned())]),
            &BTreeMap::from([("LANG".to_owned(), "C".to_owned())]),
        );
        let reference = ObtainedRuntimeReference::new(result, &environment);
        assert_eq!(reference.result(), result);
        assert_eq!(reference.clone(), reference);
        assert!(format!("{reference:?}").contains("ObtainedRuntimeReference"));

        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            waking_id,
            &plan,
            ReuseOutcome::Miss,
            None,
            &reference,
            envelope(),
            SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        );

        assert_eq!(waking.runtime_resolution_result(), result);
        assert_eq!(
            waking.environment(),
            &BTreeMap::from([
                ("LANG".to_owned(), EnvironmentVariableSource::Authored),
                (
                    "PATH".to_owned(),
                    EnvironmentVariableSource::ProviderDefault
                ),
            ])
        );

        let rendered = encoded(waking.to_canonical_bytes());
        assert!(rendered.contains(&format!(r#""runtime_resolution_result":"{result}""#)));
        assert!(
            rendered.contains(r#""environment":{"LANG":"authored","PATH":"provider_default"}"#)
        );
        assert!(
            !rendered.contains("/bin") && !rendered.contains(r#""C""#),
            "the provenance explains, and states no value"
        );

        // The identity law §9.1 insists on: the body changed, the observation
        // identity did not, and it is still the UUIDv7 it was minted as.
        assert_eq!(waking.waking(), waking_id);
        assert_eq!(waking.id().kind(), RecordKind::Waking);
        let decoded = Waking::decode(&waking.to_canonical_bytes()).expect("a Waking reads back");
        assert_eq!(decoded, waking);
        assert_eq!(decoded.to_canonical_bytes(), waking.to_canonical_bytes());
        assert_eq!(decoded.waking(), waking_id);
    }

    /// The environment member's names are data, so its reader enumerates — and
    /// a body whose provenance is the wrong shape, or names a source this build
    /// does not list, is refused rather than interpreted generously.
    #[test]
    fn a_recorded_environment_provenance_this_build_cannot_read_is_refused() {
        let plan = planned();
        let waking = waking_of(&plan, WakingId::generate());
        let bytes = waking.to_canonical_bytes();
        let text = String::from_utf8(bytes).expect("canonical bytes are UTF-8");

        let unknown = text.replace(r#""environment":{}"#, r#""environment":{"PATH":"ambient"}"#);
        assert_eq!(
            Waking::decode(unknown.as_bytes()).unwrap_err(),
            RecordDecodeError::UnreadableValue {
                member: "PATH".to_owned(),
                value: "ambient".to_owned(),
            }
        );

        let shaped = text.replace(r#""environment":{}"#, r#""environment":{"PATH":7}"#);
        assert_eq!(
            Waking::decode(shaped.as_bytes()).unwrap_err(),
            RecordDecodeError::UnexpectedShape {
                member: "PATH".to_owned(),
                expected: "a string",
            }
        );
    }

    /// §8.3's durable half: the terminal fact explains this attempt's secret
    /// requirements — what was required, how, from where, whether it resolved,
    /// and whether the ephemeral state was removed — and carries no value.
    #[test]
    fn a_waking_result_carries_the_non_secret_provenance_of_its_secret_delivery() {
        let plan = planned();
        let graph = giwri_ritual::ValidatedRitual::validate(
            giwri_grammar::RitualDocument::parse(
                "giwri_schema = \"0.5.0\"\n[ritual]\ndefault-runtime = \"agent\"\n\
                 name = \"r\"\nentries = [\"only\"]\n[ritual.runtime.agent]\n\
                 secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n\
                 [ritual.summon.only]\ncommand = [\"true\"]\n",
            )
            .expect("the fixture parses")
            .ritual,
        )
        .expect("the fixture validates");
        let requirement = &graph
            .runtime(&name("only"))
            .expect("one pinned Runtime")
            .secrets[0];

        let provenance = SecretDeliveryProvenance::of(vec![
            crate::secret_resolution::SecretProvenance::unresolved(
                requirement,
                "invocation-environment",
            ),
        ])
        .with_cleanup(CleanupOutcome::Removed);

        let result = WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            WakingId::generate(),
            plan.activation(),
            TerminalClassification::resolved(),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
            Vec::new(),
            StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            provenance.clone(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
            ObservationDuration::from_millis(4),
        );

        assert_eq!(result.secrets(), &provenance);
        let rendered = encoded(result.to_canonical_bytes());
        assert!(rendered.contains(r#""secret_delivery":{"#), "{rendered}");
        assert!(rendered.contains(r#""ref":"agent-api""#), "{rendered}");
        assert!(rendered.contains(r#""delivery":"env""#), "{rendered}");
        assert!(rendered.contains(r#""resolved":false"#), "{rendered}");

        // The read direction: `why waking` reads exactly this back through
        // `WakingResultEvidence`, and never sees a secret value because none
        // was ever written.
        let evidence = WakingResultEvidence::decode(&result.to_canonical_bytes())
            .expect("the evidence half reads the same body back");
        assert_eq!(evidence.secrets().cleanup(), Some(&CleanupOutcome::Removed));
        let recorded = &evidence.secrets().secrets()[0];
        assert_eq!(recorded.reference().as_str(), "agent-api");
        assert_eq!(recorded.delivery(), "env");
        assert_eq!(recorded.target(), "AGENT_API_KEY");
        assert_eq!(recorded.source(), "invocation-environment");
        assert!(!recorded.resolved());
    }

    /// A history read validates the whole body before it believes a projection
    /// of it.
    ///
    /// Three bodies the projections accept and the family never wrote: one
    /// carrying a top-level member this build has never heard of, one whose
    /// `terminal_evidence` is not the shape its code registers, and one whose
    /// identity belongs to another family. A projection does not close the body
    /// and does not look inside the evidence, so each of them renders as
    /// authoritative history with the offending part silently dropped — which is
    /// exactly the failure a full pass in front of it removes.
    #[test]
    fn a_waking_result_body_is_validated_whole_before_any_projection_is_believed() {
        let plan = planned();
        let truthful = WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            WakingId::generate(),
            plan.activation(),
            TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
            Vec::new(),
            StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
            ObservationDuration::from_millis(4),
        );
        let written = String::from_utf8(truthful.to_canonical_bytes()).expect("canonical UTF-8");
        WakingResult::validate_body(written.as_bytes()).expect("what was written validates");

        let unheard_of = written.replacen('{', r#"{"invented":"member","#, 1);
        let misshapen = written.replace(
            r#""terminal_evidence":{"exit_code":3}"#,
            r#""terminal_evidence":{"signal":9}"#,
        );
        let foreign = written.replace(
            &truthful.id().to_string(),
            &RecordId::generate(RecordKind::Waking).to_string(),
        );
        let mismatched = written.replace(
            r#""disposition":"execution_failed""#,
            r#""disposition":"skipped""#,
        );

        for (why, body) in [
            ("an unclaimed top-level member", &unheard_of),
            ("evidence of the wrong registered shape", &misshapen),
            ("an identity of another family", &foreign),
            (
                "a code that does not belong to the disposition",
                &mismatched,
            ),
        ] {
            assert!(
                WakingResult::validate_body(body.as_bytes()).is_err(),
                "{why} was admitted as a whole WakingResult"
            );
        }

        // And the projections, unchanged, still read what they read — the fix is
        // that a history read runs the full pass in front of them, not that the
        // projections stopped being projections.
        assert!(WakingResultEvidence::decode(unheard_of.as_bytes()).is_ok());
        assert!(WakingResultFacts::decode(unheard_of.as_bytes()).is_ok());
    }

    /// The full pass covers the whole evidence vocabulary and both harvested
    /// shapes, not the one code that happened to be written first.
    ///
    /// Each registered [`DetailCode`] carries an evidence shape the registry
    /// assigns it, and a body whose `terminal_evidence` is a different shape is
    /// one this engine never wrote — including the two directions that are easy
    /// to get wrong in opposite ways: a value where the code carries none, and
    /// none where the code carries one.
    #[test]
    fn every_registered_evidence_and_harvested_shape_is_held_to_the_shape_it_registers() {
        let plan = planned();
        let truthful = WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            WakingId::generate(),
            plan.activation(),
            TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
            Vec::new(),
            StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
            ObservationDuration::from_millis(4),
        );
        WakingResult::validate_body(&truthful.to_canonical_bytes())
            .expect("the shape this test varies from is itself valid");

        // Every registered evidence shape, through the same pass: the check is
        // the whole vocabulary's, not one code's.
        for detail in [
            DispositionDetail::nonzero_exit(7),
            DispositionDetail::signalled(9),
            DispositionDetail::timeout(),
            DispositionDetail::slot_missing(name("report")),
            DispositionDetail::input_conflicted(vec![crate::ConflictBinding::new(
                "build.artifacts",
                "/in",
            )]),
        ] {
            let shaped = WakingResult::new(
                plan.mint_record(RecordKind::WakingResult),
                WakingId::generate(),
                plan.activation(),
                TerminalClassification::detailed(detail),
                // The prose branch of the outcome vocabulary: validated for shape
                // and deliberately never reconstructed.
                AttemptOutcome::NeverLaunched(crate::PreLaunchFailure::SecretUnresolved {
                    reference: name("agent-api"),
                    reason: crate::SecretUnavailable::Unconfigured,
                    diagnostic: None,
                }),
                Vec::new(),
                StdioFacts::undrained(),
                EvidenceRetention::OnlyWhenResolved,
                vec![
                    HarvestedValue {
                        scope: view_path("/dist"),
                        path: view_path("/dist/one.txt"),
                        change: HarvestedChange::Added {
                            kind: TreeEntryKind::File,
                            value: Some(digest(b"one")),
                        },
                    },
                    HarvestedValue {
                        scope: view_path("/dist"),
                        path: view_path("/dist/gone.txt"),
                        change: HarvestedChange::Removed,
                    },
                    HarvestedValue {
                        scope: view_path("/dist"),
                        path: view_path("/dist/inner"),
                        change: HarvestedChange::Modified {
                            kind: TreeEntryKind::Directory,
                            value: None,
                        },
                    },
                ],
                CleanupOutcome::Removed,
                SecretDeliveryProvenance::default(),
                ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Unknown),
                ObservationDuration::from_millis(9),
            );
            let bytes = shaped.to_canonical_bytes();
            WakingResult::validate_body(&bytes).expect("every registered shape validates");

            // And each one refused when its evidence is not the shape its own
            // code registers: a value where the code carries none, and none
            // where the code carries one.
            let written = String::from_utf8(bytes).expect("canonical UTF-8");
            let swapped = if written.contains(r#""terminal_evidence":null"#) {
                written.replace(
                    r#""terminal_evidence":null"#,
                    r#""terminal_evidence":{"exit_code":1}"#,
                )
            } else {
                let opened = written
                    .find(r#""terminal_evidence":"#)
                    .expect("the member is written");
                let closed = written[opened..].find('}').expect("its object closes") + opened + 1;
                format!(
                    "{}\"terminal_evidence\":null{}",
                    &written[..opened],
                    &written[closed..]
                )
            };
            assert!(
                WakingResult::validate_body(swapped.as_bytes()).is_err(),
                "evidence of the wrong registered shape was admitted: {swapped}"
            );
        }
    }

    /// A harvested entry is held to the shape its own change registers.
    ///
    /// `kind` and `value` are written when — and only when — the change added or
    /// modified something, so a body stating either for a removal, or omitting
    /// the kind for an addition, is one the encoder has no way to produce.
    #[test]
    fn a_harvested_entry_states_only_what_its_own_change_can_carry() {
        let plan = planned();
        let written = String::from_utf8(
            WakingResult::new(
                plan.mint_record(RecordKind::WakingResult),
                WakingId::generate(),
                plan.activation(),
                TerminalClassification::resolved(),
                AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
                Vec::new(),
                StdioFacts::undrained(),
                EvidenceRetention::Always,
                Vec::new(),
                CleanupOutcome::Removed,
                SecretDeliveryProvenance::default(),
                ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
                ObservationDuration::from_millis(4),
            )
            .to_canonical_bytes(),
        )
        .expect("canonical UTF-8");

        // A removal that states a kind it cannot have, and an addition that
        // states none: both are shapes the encoder has no way to write.
        let harvested = |body: &str| {
            let removal = written.replace(r#""harvested":[]"#, &format!(r#""harvested":[{body}]"#));
            WakingResult::validate_body(removal.as_bytes()).is_err()
        };
        assert!(harvested(
            r#"{"change":"removed","kind":"file","path":"/d/x","scope":"/d"}"#
        ));
        assert!(harvested(
            r#"{"change":"added","path":"/d/x","scope":"/d"}"#
        ));
        assert!(harvested(
            r#"{"change":"added","kind":"invented","path":"/d/x","scope":"/d"}"#
        ));
        assert!(harvested(
            r#"{"change":"added","kind":"file","path":"not-a-view-path","scope":"/d"}"#
        ));
        assert!(harvested(
            r#"{"change":"added","kind":"file","path":"/d/x","scope":"/d","value":"nonsense"}"#
        ));
        assert!(harvested(
            r#"{"change":"invented","kind":"file","path":"/d/x","scope":"/d"}"#
        ));
        assert!(!harvested(
            r#"{"change":"removed","path":"/d/x","scope":"/d"}"#
        ));
    }

    /// The two remaining ways a body can state something this encoder cannot
    /// write: an evidence number outside the range a canonical integer holds,
    /// and an attempt outcome of a kind this build never emits.
    #[test]
    fn a_body_stating_what_the_encoder_cannot_write_is_refused() {
        let plan = planned();
        let written = String::from_utf8(
            WakingResult::new(
                plan.mint_record(RecordKind::WakingResult),
                WakingId::generate(),
                plan.activation(),
                TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
                AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
                vec![candidate("workspace", b"tree")],
                StdioFacts::undrained(),
                EvidenceRetention::Always,
                Vec::new(),
                CleanupOutcome::Removed,
                SecretDeliveryProvenance::default(),
                ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
                ObservationDuration::from_millis(4),
            )
            .to_canonical_bytes(),
        )
        .expect("canonical UTF-8");
        WakingResult::validate_body(written.as_bytes()).expect("the shape it varies from is valid");

        let wide = written.replace(r#""exit_code":3"#, r#""exit_code":2147483648"#);
        assert!(
            WakingResult::validate_body(wide.as_bytes()).is_err(),
            "an exit code wider than the encoder can write was admitted"
        );

        let invented = written.replace(r#""kind":"exited""#, r#""kind":"invented""#);
        assert!(
            WakingResult::validate_body(invented.as_bytes()).is_err(),
            "an attempt outcome of a kind this build never writes was admitted"
        );

        // And the nested members read by the codecs that own them: a
        // `secret_delivery` envelope that is not the shape its own decoder
        // writes is refused here rather than skipped past.
        let opened = written
            .find(r#""secret_delivery":"#)
            .expect("the member is written");
        let closed = written[opened..].find('}').expect("its object closes") + opened + 1;
        let hollow = format!(
            "{}\"secret_delivery\":{{}}{}",
            &written[..opened],
            &written[closed..]
        );
        assert!(
            WakingResult::validate_body(hollow.as_bytes()).is_err(),
            "a secret-delivery envelope of the wrong shape was admitted"
        );
    }

    /// The per-stream vocabularies are closed and read back exactly, because a
    /// Waking records the effective values and every reader of that record
    /// inverts the same table that wrote them.
    #[test]
    fn the_stream_vocabularies_round_trip_their_recorded_spellings() {
        for mode in CaptureRetention::ALL {
            assert_eq!(CaptureRetention::of_keyword(mode.keyword()), Some(mode));
            assert_eq!(mode.to_string(), mode.keyword());
        }
        assert_eq!(CaptureRetention::of_keyword("kept"), None);
        assert_ne!(CaptureRetention::Semantic, CaptureRetention::Discard);
        assert!(format!("{:?}", CaptureRetention::Diagnostic).contains("Diagnostic"));

        assert_eq!(StreamEnvelope::default(), StreamEnvelope::Uncaptured);
        assert_eq!(StreamEnvelope::Uncaptured.keyword(), "uncaptured");
        assert_eq!(StreamEnvelope::of_ceiling(None), StreamEnvelope::Uncaptured);
        assert_eq!(
            StreamEnvelope::of_ceiling(Some(7)),
            StreamEnvelope::Captured
        );
        assert_eq!(StreamEnvelope::Captured.keyword(), "captured");
        assert!(format!("{:?}", StreamEnvelope::Uncaptured).contains("Uncaptured"));
    }

    /// The envelope's member names are a closed set, asserted rather than
    /// inferred from a rendering.
    ///
    /// The reuse key digests this encoder's output wholesale, so anything that
    /// joined the envelope would join the key unnoticed — retention policy, an
    /// observation, a second spelling of a ceiling. Five members and no others:
    /// the ceilings as one value, the network authority, the visible scopes,
    /// and each stream's mode. `ceiling_ms` and the per-stream `limit_bytes`
    /// were absorbed into `ceilings` rather than kept beside it, which is what
    /// makes "one value, one encoder" true rather than aspirational.
    #[test]
    fn the_envelopes_member_names_are_a_closed_set() {
        let envelope = EnvelopeSummary::new(
            vec![EnvelopeScope::new(view_path("/dist"), BindingKind::Create)],
            NetworkAuthority::Granted,
            EffectiveResourceCeilings::resolved(
                Duration::from_secs(5),
                Some(4_096),
                Some(4_096),
                giwri_sandbox::SandboxKind::Unsandboxed,
            ),
        );
        let encoded = envelope.to_canonical_value();
        let members = encoded.members().expect("an envelope encodes as an object");
        assert_eq!(
            members
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            vec!["ceilings", "network", "scope", "stderr", "stdout"]
        );
        for stream in ["stderr", "stdout"] {
            let member = members
                .iter()
                .find(|(name, _)| name == stream)
                .map(|(_, value)| value)
                .expect("both streams are stated");
            assert_eq!(
                member
                    .members()
                    .expect("a stream encodes as an object")
                    .iter()
                    .map(|(name, _)| name.as_str())
                    .collect::<Vec<_>>(),
                vec!["mode"],
                "a stream states its mode and no ceiling of its own"
            );
        }
    }

    /// Both stream members of the envelope read back, and a mode this build
    /// never wrote is refused rather than read as one it did.
    #[test]
    fn the_envelope_reads_its_stream_members_back_and_refuses_an_unknown_mode() {
        let envelope = EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::resolved(
                Duration::from_secs(5),
                Some(4_096),
                None,
                giwri_sandbox::SandboxKind::LinuxNamespaces,
            ),
        );
        assert_eq!(envelope.stdout(), StreamEnvelope::Captured);
        assert_eq!(envelope.stderr(), StreamEnvelope::Uncaptured);

        let rendered = String::from_utf8(envelope.to_canonical_value().to_canonical_bytes())
            .expect("canonical bytes");
        let parsed_body =
            giwri_domain::CanonicalJson::parse(rendered.as_bytes()).expect("it parses");
        let read = BodyReader::item("envelope", &parsed_body, EnvelopeSummary::decode)
            .expect("what was written reads back");
        assert_eq!(read, envelope);

        let foreign = rendered.replace("\"uncaptured\"", "\"maybe\"");
        let parsed_body =
            giwri_domain::CanonicalJson::parse(foreign.as_bytes()).expect("it parses");
        assert!(matches!(
            BodyReader::item("envelope", &parsed_body, EnvelopeSummary::decode).unwrap_err(),
            RecordDecodeError::Malformed(_)
        ));

        // A body whose stream mode disagrees with the ceiling it is derived
        // from is a body no conforming encoder wrote: reading it would pick
        // one of two contracts and record the choice as a fact.
        let disagreeing = rendered.replace(
            r#""stdout":{"mode":"captured"}"#,
            r#""stdout":{"mode":"uncaptured"}"#,
        );
        let parsed_body =
            giwri_domain::CanonicalJson::parse(disagreeing.as_bytes()).expect("it parses");
        let refused = BodyReader::item("envelope", &parsed_body, EnvelopeSummary::decode)
            .expect_err("the two spellings must agree");
        assert!(format!("{refused}").contains("stdout is recorded uncaptured"));
    }

    /// One attempt now owns two ephemeral directories, and the record carries
    /// one cleanup fact. The join keeps the worse of the two, because "removed"
    /// beside a failure would claim residue was cleared when some of it was
    /// not.
    #[test]
    fn two_removals_join_to_the_worse_of_them() {
        let failed = CleanupOutcome::Failed("the view would not go".to_owned());
        let other = CleanupOutcome::Failed("nor would the capture".to_owned());

        assert_eq!(
            CleanupOutcome::Removed.merged(CleanupOutcome::Removed),
            CleanupOutcome::Removed
        );
        assert_eq!(
            CleanupOutcome::Removed.merged(CleanupOutcome::Retained),
            CleanupOutcome::Retained
        );
        assert_eq!(
            CleanupOutcome::Retained.merged(CleanupOutcome::Removed),
            CleanupOutcome::Retained
        );
        assert_eq!(failed.clone().merged(CleanupOutcome::Removed), failed);
        assert_eq!(CleanupOutcome::Removed.merged(failed.clone()), failed);
        assert_eq!(CleanupOutcome::Retained.merged(failed.clone()), failed);
        assert_eq!(
            failed.clone().merged(other),
            failed,
            "and the first failure is the one that is kept, so the answer is stable"
        );
    }
}
