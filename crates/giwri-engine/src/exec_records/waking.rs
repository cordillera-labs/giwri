use crate::activation::{ActivationPlan, AttemptCoordinates, ReuseOutcome};
use crate::process_environment::{EffectiveEnvironment, EnvironmentVariableSource};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, decode_timestamp, member, parsed,
    record_identity, timestamp_value,
};
use crate::reuse_key::ReuseKey;
use giwri_domain::{
    ActivationId, CanonicalJson, DigestDomain, ExecutionContinuationId, ExecutorInstanceId,
    ObservationTimestamp, RecordId, RecordKind, WakingId,
};
use giwri_grammar::{AmbiguousRetry, Name, ReusePolicy};
use giwri_sandbox::SandboxKind;
use std::collections::BTreeMap;

use super::EnvelopeSummary;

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
        let payload_identity = sandbox.effective_identity(plan.payload_identity());
        let envelope = match sandbox {
            SandboxKind::LinuxNamespaces => {
                envelope.identifying_payload_as(plan.payload_identity())
            }
            SandboxKind::Unsandboxed => envelope,
        };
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
