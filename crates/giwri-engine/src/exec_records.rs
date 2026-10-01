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
    BodyReader, RecordDecodeError, activation_observation_members, body, body_with_schema,
    current_timestamp, decode_timestamp, member, optional_timestamp, parsed, record_identity,
    timestamp_value,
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
    fn content_reference(
        value: &CanonicalJson,
    ) -> Result<Option<ContentDigest>, RecordDecodeError> {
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
            let preserved = item
                .optional_text("value")?
                .map(|text| {
                    text.parse()
                        .map_err(|_| RecordDecodeError::UnreadableValue {
                            member: "value".to_owned(),
                            value: text.to_owned(),
                        })
                })
                .transpose()?;
            if removed {
                return match (kind, preserved) {
                    (None, None) => Ok(None),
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
            Ok(preserved)
        })
    }

    fn validate(value: &CanonicalJson) -> Result<(), RecordDecodeError> {
        Self::content_reference(value).map(|_| ())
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

    /// When this terminal attempt fact was observed.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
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

    /// Validates a whole recorded body and returns every stored CAS reference
    /// it carries, including slot candidates, harvested payload values, and
    /// retained stream fragments.
    ///
    /// Narrow projections such as [`WakingResultFacts`] intentionally do not
    /// close the whole body. Reclamation is a trust boundary, so this first
    /// runs the family's full validator and only then extracts references from
    /// the validated body.
    pub(crate) fn content_references_from_body(
        bytes: &[u8],
    ) -> Result<(RecordId, Vec<ContentDigest>), RecordDecodeError> {
        Self::validate_body(bytes)?;
        let parsed_body = parsed(bytes)?;
        BodyReader::of_record_projection(&parsed_body, |reader| {
            let id = record_identity(reader, RecordKind::WakingResult)?;
            let mut references = Vec::new();
            reader.object("candidate", |candidates| {
                for (name, value) in candidates.entries() {
                    if let RecordedSlot::Satisfied { value, .. } =
                        RecordedSlot::decode(name, value)?
                    {
                        references.push(value);
                    }
                }
                Ok(())
            })?;
            let stdio = reader.object("stdio", StdioFacts::decode)?;
            references.extend(stdio.referenced_values());
            for harvested in reader.array("harvested")? {
                if let Some(digest) = HarvestedValue::content_reference(harvested)? {
                    references.push(digest);
                }
            }
            Ok((id, references))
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
    observed_at: ObservationTimestamp,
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
                observed_at: reader.object("observed_at", decode_timestamp)?,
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

    /// When this terminal attempt fact was observed.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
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
    observed_at: Option<ObservationTimestamp>,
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
                observed_at: optional_timestamp(reader, "observed_at")?,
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

    /// When the resolution was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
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
    observed_at: Option<ObservationTimestamp>,
    slots: Vec<SlotCandidate>,
}

// clone-accepted: the projection and full-value record intentionally share a small read API; a trait would couple distinct record views just to avoid trivial getters.
impl ActivationResolution {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::ActivationResolution;

    /// The resolution of `activation` on `basis`, exposing `slots`.
    #[must_use]
    pub fn new(
        id: RecordId,
        activation: ActivationId,
        basis: Basis,
        slots: Vec<SlotCandidate>,
    ) -> Self {
        Self::new_at(id, activation, basis, slots, current_timestamp())
    }

    /// Creates a resolution with an explicit chronology value.
    #[must_use]
    pub const fn new_at(
        id: RecordId,
        activation: ActivationId,
        basis: Basis,
        slots: Vec<SlotCandidate>,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            activation,
            basis,
            continuation: None,
            observed_at: Some(observed_at),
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
    pub fn of_substitution(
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

    /// When this resolution was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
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

    /// Reads the full recorded body, validates every stated member, and
    /// returns all slot-value references without inventing slot kinds the body
    /// does not record.
    pub(crate) fn content_references_from_body(
        bytes: &[u8],
    ) -> Result<(RecordId, Vec<ContentDigest>), RecordDecodeError> {
        let parsed_body = parsed(bytes)?;
        BodyReader::of_record(&parsed_body, |reader| {
            let id = record_identity(reader, RecordKind::ActivationResolution)?;
            reader.named("activation", |text| text.parse::<ActivationId>().ok())?;
            reader.named("basis", Basis::of_recorded)?;
            reader.optional_continuation()?;
            optional_timestamp(reader, "observed_at")?;
            let references = reader.object("slot", |slots| {
                slots
                    .entries()
                    .iter()
                    .map(|(slot, value)| {
                        giwri_grammar::Name::new(slot).map_err(|_| {
                            RecordDecodeError::UnreadableValue {
                                member: "slot".to_owned(),
                                value: slot.to_owned(),
                            }
                        })?;
                        let text =
                            value
                                .text()
                                .ok_or_else(|| RecordDecodeError::UnexpectedShape {
                                    member: "slot".to_owned(),
                                    expected: "an object mapping slot names to content digests",
                                })?;
                        text.parse()
                            .map_err(|_| RecordDecodeError::UnreadableValue {
                                member: "slot".to_owned(),
                                value: text.to_owned(),
                            })
                    })
                    .collect::<Result<Vec<ContentDigest>, _>>()
            })?;
            Ok((id, references))
        })
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = activation_observation_members(
            self.id,
            self.activation,
            self.continuation,
            self.observed_at,
        );
        members.push(member(
            "basis",
            CanonicalJson::string(self.basis.to_string()),
        ));
        members.push(member(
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
        ));
        body(members)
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
#[path = "exec_records/tests.rs"]
mod tests;
