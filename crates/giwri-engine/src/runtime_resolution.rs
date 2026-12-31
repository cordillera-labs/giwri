//! The two runtime-provider record families, the moment provider work becomes
//! permissible, and the executor-local reuse that keeps it from being repeated.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §3.1 refuses to let
//! runtime construction happen anonymously:
//!
//! > GIWRI therefore gives runtime-provider activity its own authority boundary
//! > and retained history rather than performing it anonymously before a
//! > Waking.
//!
//! and gives the ordering exactly:
//!
//! ```text
//! pinned Runtime definition
//!         |
//!         v
//! Preserve + Record RuntimeResolution
//!         |   authoritative provider-operation identity
//!         v
//! provider resolve / fetch / build / realize
//!         |
//!         v
//! Preserve + Record RuntimeResolutionResult
//!         |
//!         +---- failed ------> retained provider failure; no Waking exists
//!         |
//!         `---- resolved ----> Runtime realization identity/provenance
//! ```
//!
//! # The ordering is a type, not a convention
//!
//! [`RuntimeProvider::realize`] takes a [`ProviderAuthority`], and a
//! `ProviderAuthority` exists only where a [`giwri_store::Finalized`] names the
//! `RuntimeResolution` it is authority for. So the first law —
//!
//! > provider activity that may be externally observable does not begin before
//! > the RuntimeResolution is durable
//!
//! — is not something [`resolve_runtime`] remembers to do in the right order.
//! It is something no caller can do in any other order, because the value that
//! permits provider work cannot be constructed before the admission that
//! justifies it. Rearranging this module cannot violate it, and neither can a
//! provider outside this crate, which cannot build one at all.
//!
//! Preserve-before-Record beneath that is the ordinary structural guarantee:
//! [`giwri_store::RecordTransaction::admit`] accepts a `Preserved` token and
//! nothing else.
//!
//! # Provider ambiguity is not Waking ambiguity
//!
//! A `RuntimeResolution` with no result is the fourth law's state:
//!
//! > a RuntimeResolution with no RuntimeResolutionResult is an **ambiguous
//! > provider operation**, not an ambiguous Waking. It proves no workflow
//! > payload may have run
//!
//! [`provider_operations`] reports it as [`ProviderOperationState::Ambiguous`]
//! and does nothing else with it. It fabricates no result, authorizes no
//! Waking, and — unlike [`crate::instance_recovery`]'s ambiguous row — reaches
//! no replay decision at all, because the fifth law says the Summon's policy
//! has no jurisdiction here:
//!
//! > Summon `ambiguous_retry` does not govern RuntimeResolution replay.
//!
//! What may be repeated is a question about the provider's own contract, and
//! each provider adapter answers it for itself.
//!
//! # Reuse is about local availability, and re-resolution is about the
//! definition
//!
//! [`HeldRuntimes`] is §3.1's reuse law. A successful result supports as many
//! Wakings as the executor can still supply its realization to, and GIWRI
//! "should not repeat provider work merely because another Waking uses the
//! same already-available realization". When the realization is gone, a *new*
//! authoritative operation begins — constrained by the pinned Runtime
//! definition and never by a previous Waking, which is why a mutable source may
//! truthfully resolve to something else and an immutable one must refuse.

use crate::instance_recovery::{RecoveryFailure, recorded_family, tolerantly_recorded_family};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, decode_timestamp, member, parsed, record_identity,
    timestamp_value,
};
use crate::runtime_realization::{
    ProviderAuthority, ProviderRefusal, RealizationFacts, RuntimeProvider, RuntimeRealization,
};
use giwri_domain::CanonicalJson;
use giwri_domain::{
    ClockQuality, ContentDigest, DigestDomain, ExecutionContinuationId, ExecutorInstanceId,
    ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::Name;
use giwri_ritual::EffectiveRuntime;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
    StoreResult,
};
use std::collections::HashMap;
use std::fmt;

/// What one runtime resolution is for: the pinned Runtime definition, and the
/// execution context authorizing provider work against it.
///
/// It carries no Summon and no Activation. A successful result may support many
/// Wakings across many Summons, so naming one here would be recording a
/// relationship the reuse law explicitly does not have.
#[derive(Debug, Clone, Copy)]
pub struct ResolutionRequest<'graph> {
    runtime: EffectiveRuntime<'graph>,
    continuation: ExecutionContinuationId,
    executor: ExecutorInstanceId,
}

impl<'graph> ResolutionRequest<'graph> {
    /// The request to realize `runtime`, authorized within `continuation` by
    /// `executor`.
    #[must_use]
    pub const fn new(
        runtime: EffectiveRuntime<'graph>,
        continuation: ExecutionContinuationId,
        executor: ExecutorInstanceId,
    ) -> Self {
        Self {
            runtime,
            continuation,
            executor,
        }
    }

    /// The exact pinned Runtime definition, already resolved by elaboration.
    #[must_use]
    pub const fn runtime(&self) -> EffectiveRuntime<'graph> {
        self.runtime
    }

    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    #[must_use]
    pub const fn executor(&self) -> ExecutorInstanceId {
        self.executor
    }
}

/// The durable authorization of one runtime-provider operation.
///
/// Recording this record *is* the boundary past which provider work may begin,
/// exactly as recording a `Waking` is the boundary past which user code may
/// run. There is no separate event saying provider work was permitted, because
/// this record already says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeResolution {
    id: RecordId,
    runtime: Name,
    definition: ContentDigest,
    provider: Name,
    continuation: ExecutionContinuationId,
    executor: ExecutorInstanceId,
    authorized_at: ObservationTimestamp,
}

impl RuntimeResolution {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::RuntimeResolution;

    /// The authorization for `provider` to realize `request`'s pinned Runtime
    /// definition.
    #[must_use]
    pub fn new(
        id: RecordId,
        request: &ResolutionRequest<'_>,
        provider: Name,
        authorized_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            runtime: request.runtime().name().clone(),
            definition: request.runtime().identity(),
            provider,
            continuation: request.continuation(),
            executor: request.executor(),
            authorized_at,
        }
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The authored Runtime name that selected the definition.
    ///
    /// Provenance, and never a thing to resolve again: the definition it named
    /// is already pinned below.
    #[must_use]
    pub const fn runtime(&self) -> &Name {
        &self.runtime
    }

    /// The exact environment contract this operation is for.
    #[must_use]
    pub const fn runtime_definition(&self) -> ContentDigest {
        self.definition
    }

    #[must_use]
    pub const fn provider(&self) -> &Name {
        &self.provider
    }

    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    #[must_use]
    pub const fn executor(&self) -> ExecutorInstanceId {
        self.executor
    }

    /// When this operation was authorized, as the recording executor's wall
    /// clock read it.
    ///
    /// It is what ages an operation that never authorized a Waking, and it is
    /// what protects the window between authorization and the first Waking:
    /// an operation with no Waking yet necessarily has a fresh one.
    #[must_use]
    pub const fn authorized_at(&self) -> ObservationTimestamp {
        self.authorized_at
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body(vec![
            member("authorized_at", timestamp_value(self.authorized_at)),
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member("executor", CanonicalJson::string(self.executor.to_string())),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("provider", CanonicalJson::string(self.provider.as_str())),
            member("runtime", CanonicalJson::string(self.runtime.as_str())),
            member(
                "runtime_definition",
                CanonicalJson::string(self.definition.to_string()),
            ),
        ])
    }

    /// The resolution one recorded body states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::RuntimeResolution)?,
                runtime: reader.named("runtime", |runtime| Name::new(runtime).ok())?,
                definition: reader.digest("runtime_definition", DigestDomain::RuntimeDefinition)?,
                provider: reader.named("provider", |provider| Name::new(provider).ok())?,
                continuation: reader.named("continuation", |id| id.parse().ok())?,
                executor: reader.named("executor", |id| id.parse().ok())?,
                authorized_at: reader.object("authorized_at", decode_timestamp)?,
            })
        })
    }
}

/// The known result of one authorized provider operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionOutcome {
    /// A realization was obtained, described at the provider's honest strength.
    Resolved(RealizationFacts),
    /// The provider could not realize the definition. No Waking follows.
    Failed(ProviderRefusal),
}

impl ResolutionOutcome {
    /// The stable keyword this outcome is recorded as.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Resolved(_) => "resolved",
            Self::Failed(_) => "failed",
        }
    }
}

/// The durable known result of one runtime-provider operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeResolutionResult {
    id: RecordId,
    resolution: RecordId,
    outcome: ResolutionOutcome,
    observed_at: ObservationTimestamp,
}

impl RuntimeResolutionResult {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::RuntimeResolutionResult;

    /// The successful result of `resolution`, which obtained `realization`.
    #[must_use]
    pub const fn resolved(
        id: RecordId,
        resolution: RecordId,
        realization: RealizationFacts,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            resolution,
            outcome: ResolutionOutcome::Resolved(realization),
            observed_at,
        }
    }

    /// The failed result of `resolution`, refused as `refusal`.
    #[must_use]
    pub const fn failed(
        id: RecordId,
        resolution: RecordId,
        refusal: ProviderRefusal,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            resolution,
            outcome: ResolutionOutcome::Failed(refusal),
            observed_at,
        }
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The authoritative operation this reports.
    #[must_use]
    pub const fn resolution(&self) -> RecordId {
        self.resolution
    }

    #[must_use]
    pub const fn outcome(&self) -> &ResolutionOutcome {
        &self.outcome
    }

    /// When the provider result was observed, as the recording executor's
    /// wall clock read it.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// What was obtained, when anything was.
    #[must_use]
    pub const fn realization(&self) -> Option<&RealizationFacts> {
        match &self.outcome {
            ResolutionOutcome::Resolved(facts) => Some(facts),
            ResolutionOutcome::Failed(_) => None,
        }
    }

    /// The canonical RFC 8785 bytes of this record body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        // Absent rather than null on both arms: a failure obtained no
        // realization to describe, and a success was not refused. An explicit
        // null on either would be stating a fact that does not exist.
        let mut members = vec![
            member("id", CanonicalJson::string(self.id.to_string())),
            member("observed_at", timestamp_value(self.observed_at)),
            member("outcome", CanonicalJson::string(self.outcome.keyword())),
            member(
                "resolution",
                CanonicalJson::string(self.resolution.to_string()),
            ),
        ];
        match &self.outcome {
            ResolutionOutcome::Resolved(facts) => {
                members.push(member("realization", facts.to_canonical_value()));
            }
            ResolutionOutcome::Failed(refusal) => {
                members.push(member("failure", refusal.to_canonical_value()));
            }
        }
        body(members)
    }

    /// The result one recorded body states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits. A body whose
    /// outcome promises an arm the body does not carry contradicts itself and
    /// is refused rather than repaired.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record(&body, |reader| {
            let outcome = match reader.text("outcome")? {
                "resolved" => ResolutionOutcome::Resolved(
                    reader.object("realization", RealizationFacts::decode)?,
                ),
                "failed" => {
                    ResolutionOutcome::Failed(reader.object("failure", ProviderRefusal::decode)?)
                }
                other => {
                    return Err(RecordDecodeError::UnreadableValue {
                        member: "outcome".to_owned(),
                        value: other.to_owned(),
                    });
                }
            };
            Ok(Self {
                id: record_identity(reader, RecordKind::RuntimeResolutionResult)?,
                resolution: reader.named("resolution", |id| id.parse().ok())?,
                outcome,
                observed_at: reader.object("observed_at", decode_timestamp)?,
            })
        })
    }
}

/// Makes one `RuntimeResolution` authoritative, which is what authorizes
/// provider work.
///
/// The body is preserved and the identity admitted, alone, in its own
/// transaction. Returning with the [`ProviderAuthority`] is the boundary: a
/// caller that has not seen this return holds no authority, and there is no
/// other way to obtain one.
///
/// # Errors
///
/// Returns the storage failure that prevented the body from being preserved or
/// the admission from finalizing. A caller receiving one must not ask a
/// provider for anything: the operation was never authorized.
pub fn record_runtime_resolution<'graph, P, R, V>(
    content: &ContentStore<P>,
    registry: &R,
    provider: &V,
    request: &ResolutionRequest<'graph>,
    authorized_at: ObservationTimestamp,
) -> StoreResult<(RuntimeResolution, ProviderAuthority<'graph>)>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
    V: RuntimeProvider,
{
    let resolution = RuntimeResolution::new(
        RecordId::generate(RecordKind::RuntimeResolution),
        request,
        provider.provider().clone(),
        authorized_at,
    );
    let preserved =
        content.preserve(RuntimeResolution::DOMAIN, &resolution.to_canonical_bytes())?;
    let mut transaction = registry.begin()?;
    transaction.admit(resolution.id(), preserved)?;
    let admitted = transaction.finalize()?;

    // Only now, and only from the admission that just became durable.
    let authority = ProviderAuthority::granted(&admitted, resolution.id(), request.runtime());
    Ok((resolution, authority))
}

/// Records the known result of one authorized provider operation.
///
/// One operation has one result. This records what the caller observed and
/// does not look for a rival: the registry admits identities, not relations,
/// and [`provider_operations`] refuses a history in which two distinct results
/// claim one resolution, so a contradiction can never be read as either side.
///
/// # Errors
///
/// Returns the storage failure that prevented the body from being preserved or
/// the admission from finalizing. The operation is then ambiguous: durable
/// authority with no durable result.
pub fn record_runtime_resolution_result<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    result: &RuntimeResolutionResult,
) -> StoreResult<Finalized>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved = content.preserve(
        RuntimeResolutionResult::DOMAIN,
        &result.to_canonical_bytes(),
    )?;
    let mut transaction = registry.begin()?;
    transaction.admit(result.id(), preserved)?;
    transaction.finalize()
}

/// Why a runtime could not be obtained.
#[derive(Debug)]
pub enum RuntimeResolutionError {
    /// The provider refused, and said so durably. No Waking follows, and the
    /// refusal is history rather than an error to be retried blindly.
    Refused {
        /// The durable result that records the refusal.
        result: RecordId,
        /// What the provider said.
        refusal: ProviderRefusal,
    },
    /// Storage could not make an authoritative fact durable.
    Storage(StoreError),
}

#[cfg(test)]
impl RuntimeResolutionError {
    /// The provider's refusal, when this is one: how a specimen reads it.
    pub(crate) const fn refusal(&self) -> Option<&ProviderRefusal> {
        match self {
            Self::Refused { refusal, .. } => Some(refusal),
            Self::Storage(_) => None,
        }
    }
}

impl fmt::Display for RuntimeResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused { result, refusal } => {
                write!(f, "the runtime provider refused with '{}'", refusal.code())?;
                let detail = Name::new("detail").expect("a canonical name");
                if let Some(detail) = refusal.provenance().get(&detail) {
                    write!(f, " ({detail})")?;
                }
                write!(f, ", recorded as {result}")
            }
            Self::Storage(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RuntimeResolutionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused { .. } => None,
            Self::Storage(error) => Some(error),
        }
    }
}

impl From<StoreError> for RuntimeResolutionError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

/// One realization this executor obtained and can still supply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObtainedRuntime<Z> {
    result: RecordId,
    definition: ContentDigest,
    realization: Z,
}

impl<Z> ObtainedRuntime<Z> {
    /// The realization `realization`, obtained for `definition` under the
    /// successful result `result`.
    ///
    /// `pub(crate)`, used by [`resolve_runtime`] and by the tests of the
    /// stages *after* it. Everything a Waking does once a provider has
    /// answered is generic over the realization, and stating one directly is
    /// how that half is measured without a provider ecosystem's tooling
    /// standing behind every case.
    pub(crate) const fn obtained(
        result: RecordId,
        definition: ContentDigest,
        realization: Z,
    ) -> Self {
        Self {
            result,
            definition,
            realization,
        }
    }

    /// The successful result whose realization this is. Every Waking that runs
    /// under it records exactly this identity.
    #[must_use]
    pub const fn result(&self) -> RecordId {
        self.result
    }

    /// The pinned Runtime definition it was obtained for.
    #[must_use]
    pub const fn runtime_definition(&self) -> ContentDigest {
        self.definition
    }

    /// The realization itself, which is executor-local and not history.
    #[must_use]
    pub const fn realization(&self) -> &Z {
        &self.realization
    }
}

/// Performs one complete authoritative provider operation.
///
/// This is the whole ordering, once: authorize, realize, record the known
/// result. It never reuses anything — [`HeldRuntimes::obtain`] is the reuse
/// seam above it — so it is also the path a deliberately weak provider takes
/// when a fresh observation per Waking is the truthful thing to record.
///
/// # Errors
///
/// Returns [`RuntimeResolutionError::Refused`] when the provider refused, with
/// the identity of the durable failed result, and
/// [`RuntimeResolutionError::Storage`] when an authoritative fact could not be
/// made durable.
pub fn resolve_runtime<P, R, V>(
    content: &ContentStore<P>,
    registry: &R,
    provider: &V,
    request: &ResolutionRequest<'_>,
    clock: ClockQuality,
) -> Result<ObtainedRuntime<V::Realization>, RuntimeResolutionError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
    V: RuntimeProvider,
{
    let (resolution, authority) = record_runtime_resolution(
        content,
        registry,
        provider,
        request,
        ObservationTimestamp::observe(clock),
    )?;

    // Everything from here is provider work under durable authority. The
    // window between this line and the result below is the ambiguous provider
    // operation the design document names, and nothing closes it.
    let realized = provider.realize(&authority);
    let id = RecordId::generate(RecordKind::RuntimeResolutionResult);
    let observed_at = ObservationTimestamp::observe(clock);
    match realized {
        Ok(realization) => {
            let result = RuntimeResolutionResult::resolved(
                id,
                resolution.id(),
                RealizationFacts::of(&realization),
                observed_at,
            );
            record_runtime_resolution_result(content, registry, &result)?;
            Ok(ObtainedRuntime::obtained(
                result.id(),
                resolution.runtime_definition(),
                realization,
            ))
        }
        Err(refusal) => {
            let result =
                RuntimeResolutionResult::failed(id, resolution.id(), refusal.clone(), observed_at);
            record_runtime_resolution_result(content, registry, &result)?;
            Err(RuntimeResolutionError::Refused {
                result: result.id(),
                refusal,
            })
        }
    }
}

/// How a Waking's realization was come by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeAcquisition {
    /// A new authoritative provider operation obtained it.
    Resolved,
    /// An already-available realization supported it, with no provider work.
    Reused,
}

impl RuntimeAcquisition {
    /// The stable keyword this is reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::Reused => "reused",
        }
    }
}

/// The successful realizations one executor still holds, keyed by the pinned
/// Runtime definition they were obtained for.
///
/// Executor-local by construction: it is a live value, never durable state, and
/// nothing about it reaches history. A second executor holding nothing is not
/// wrong about anything — it simply performs its own authoritative operation.
#[derive(Debug)]
pub struct HeldRuntimes<Z> {
    held: Vec<ObtainedRuntime<Z>>,
}

impl<Z> Default for HeldRuntimes<Z> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Z> HeldRuntimes<Z> {
    /// An executor holding nothing yet.
    #[must_use]
    pub const fn new() -> Self {
        Self { held: Vec::new() }
    }

    /// The realization to run one Waking under, reusing an available one or
    /// performing a new authoritative provider operation.
    ///
    /// The reuse question is asked of the provider, because only the provider
    /// knows whether what it handed out is still there. When the answer is no,
    /// the held entry is released and a new operation begins from the pinned
    /// Runtime definition — never from the previous realization, which is what
    /// lets an immutable source refuse and a mutable one truthfully differ.
    ///
    /// # Errors
    ///
    /// Returns [`RuntimeResolutionError`] exactly as [`resolve_runtime`] does.
    /// A refusal leaves this executor holding nothing for that definition.
    pub fn obtain<P, R, V>(
        &mut self,
        content: &ContentStore<P>,
        registry: &R,
        provider: &V,
        request: &ResolutionRequest<'_>,
        clock: ClockQuality,
    ) -> Result<(RuntimeAcquisition, &ObtainedRuntime<Z>), RuntimeResolutionError>
    where
        P: PhysicalObjectStore,
        R: RecordRegistry,
        V: RuntimeProvider<Realization = Z>,
        Z: RuntimeRealization,
    {
        let definition = request.runtime().identity();
        let existing = self
            .held
            .iter()
            .position(|held| held.definition == definition);
        if let Some(index) = existing {
            if provider.available(&self.held[index].realization) {
                return Ok((RuntimeAcquisition::Reused, &self.held[index]));
            }
            self.held.remove(index);
        }

        let fresh = self.held.len();
        self.held.push(resolve_runtime(
            content, registry, provider, request, clock,
        )?);
        Ok((RuntimeAcquisition::Resolved, &self.held[fresh]))
    }
}

/// Where one recorded provider operation stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderOperationState {
    /// A realization was obtained. A Waking may be authorized under it, once
    /// an executor establishes it still has that realization available.
    Resolved {
        /// The durable result.
        result: RecordId,
        /// What it recorded about the realization.
        realization: RealizationFacts,
    },
    /// The provider refused. No Waking exists for this operation, and none
    /// ever did.
    Failed {
        /// The durable result.
        result: RecordId,
        /// What the provider said.
        refusal: ProviderRefusal,
    },
    /// No result. The provider operation is ambiguous: provider work may or
    /// may not have happened, and no workflow payload can have run either way.
    Ambiguous,
}

impl ProviderOperationState {
    /// The stable name of this state.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Resolved { .. } => "resolved",
            Self::Failed { .. } => "failed",
            Self::Ambiguous => "ambiguous",
        }
    }

    /// Whether a Waking may be authorized on the strength of this operation.
    #[must_use]
    pub const fn authorizes_waking(&self) -> bool {
        matches!(self, Self::Resolved { .. })
    }

    /// Whether this operation is evidence that a workflow payload ran.
    ///
    /// Never. It is stated as a method rather than left implicit because the
    /// whole point of separating provider ambiguity from Waking ambiguity is
    /// that one of them carries this risk and the other cannot.
    #[must_use]
    pub const fn proves_payload_ran(&self) -> bool {
        false
    }
}

impl fmt::Display for ProviderOperationState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resolved { result, .. } => write!(f, "resolved, recorded as {result}"),
            Self::Failed { result, refusal } => {
                write!(f, "refused with '{}', recorded as {result}", refusal.code())
            }
            Self::Ambiguous => f.write_str(
                "authorized with no recorded result: provider work is ambiguous and no \
                 workflow payload ran",
            ),
        }
    }
}

/// One recorded provider operation, and where the recorded facts leave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderOperation {
    resolution: RecordId,
    definition: ContentDigest,
    state: ProviderOperationState,
}

impl ProviderOperation {
    /// The authoritative operation.
    #[must_use]
    pub const fn resolution(&self) -> RecordId {
        self.resolution
    }

    /// The pinned Runtime definition it was for.
    #[must_use]
    pub const fn runtime_definition(&self) -> ContentDigest {
        self.definition
    }

    /// Where it stands.
    #[must_use]
    pub const fn state(&self) -> &ProviderOperationState {
        &self.state
    }
}

impl fmt::Display for ProviderOperation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.resolution, self.state)
    }
}

/// Why the recorded provider history could not be read.
#[derive(Debug)]
pub enum ProviderRecoveryError {
    /// A result exists whose authorizing operation does not: provider work was
    /// recorded under authority the recovered state does not hold.
    Unauthorized {
        /// The operation the result claims.
        resolution: RecordId,
        /// The result that claims it.
        result: RecordId,
    },
    /// One operation reports more than one result. A single provider
    /// operation cannot truthfully be both resolved and failed, nor resolve
    /// to two realizations, so a second distinct result for one
    /// `RuntimeResolution` is contradictory history rather than a choice
    /// recovery may make by enumeration order.
    Contradictory {
        /// The operation both results claim.
        resolution: RecordId,
        /// Every result that claims it, in enumeration order.
        results: Vec<RecordId>,
    },
    /// The ordinary recovery read failed, and the recovered history is not one
    /// this build may act on.
    Recovery(RecoveryFailure),
}

impl fmt::Display for ProviderRecoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized { resolution, result } => write!(
                f,
                "{result} reports {resolution}, which is not authoritative: provider work \
                 could have begun before its RuntimeResolution was durable"
            ),
            Self::Contradictory {
                resolution,
                results,
            } => {
                write!(f, "{resolution} is reported by {} results (", results.len())?;
                for (index, result) in results.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{result}")?;
                }
                f.write_str(
                    "): one provider operation cannot truthfully report more than one result",
                )
            }
            Self::Recovery(failure) => failure.fmt(f),
        }
    }
}

impl std::error::Error for ProviderRecoveryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unauthorized { .. } | Self::Contradictory { .. } => None,
            Self::Recovery(failure) => Some(failure),
        }
    }
}

impl From<RecoveryFailure> for ProviderRecoveryError {
    fn from(value: RecoveryFailure) -> Self {
        Self::Recovery(value)
    }
}

/// Every recorded provider operation, and where each stands.
///
/// Composed from the ordinary trusted reads: [`recorded_family`] enumerates
/// each family through the registry and loads each body through the read that
/// verifies it against the identity that named it. There is no second
/// traversal and no second decode table here, and nothing is written.
///
/// At most one result may claim each operation. Two admissions of one result
/// identity converge in the registry and are one result; a *distinct* second
/// result for one `RuntimeResolution` — resolved beside failed, or two
/// realizations — is contradictory history, and recovery refuses it rather
/// than projecting whichever enumerates first. The invariant is enforced here,
/// at every read, rather than by a registry uniqueness constraint: admission
/// is local, sibling continuations may each record a result for one operation
/// on different executors, and evidence merge may therefore surface rivals.
/// That is preserved divergence requiring explicit reconciliation, never a
/// recency collapse, which is exactly what refusing here guarantees.
///
/// # Errors
///
/// Returns [`ProviderRecoveryError::Unauthorized`] for a result whose
/// operation is not authoritative, [`ProviderRecoveryError::Contradictory`]
/// when more than one result claims one operation, and
/// [`ProviderRecoveryError::Recovery`] when storage could not answer or a body
/// would not decode.
pub fn provider_operations<P, R>(
    content: &ContentStore<P>,
    registry: &R,
) -> Result<Vec<ProviderOperation>, ProviderRecoveryError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let resolutions: Vec<RuntimeResolution> = recorded_family(
        content,
        registry,
        RecordKind::RuntimeResolution,
        RuntimeResolution::decode,
    )?;
    let results: Vec<RuntimeResolutionResult> = recorded_family(
        content,
        registry,
        RecordKind::RuntimeResolutionResult,
        RuntimeResolutionResult::decode,
    )?;

    for result in &results {
        if !resolutions
            .iter()
            .any(|resolution| resolution.id() == result.resolution())
        {
            return Err(ProviderRecoveryError::Unauthorized {
                resolution: result.resolution(),
                result: result.id(),
            });
        }
    }
    for resolution in &resolutions {
        let claimants: Vec<RecordId> = results
            .iter()
            .filter(|result| result.resolution() == resolution.id())
            .map(RuntimeResolutionResult::id)
            .collect();
        if claimants.len() > 1 {
            return Err(ProviderRecoveryError::Contradictory {
                resolution: resolution.id(),
                results: claimants,
            });
        }
    }

    Ok(resolutions
        .iter()
        .map(|resolution| ProviderOperation {
            resolution: resolution.id(),
            definition: resolution.runtime_definition(),
            state: results
                .iter()
                .find(|result| result.resolution() == resolution.id())
                .map_or(ProviderOperationState::Ambiguous, |result| {
                    match result.outcome() {
                        ResolutionOutcome::Resolved(realization) => {
                            ProviderOperationState::Resolved {
                                result: result.id(),
                                realization: realization.clone(),
                            }
                        }
                        ResolutionOutcome::Failed(refusal) => ProviderOperationState::Failed {
                            result: result.id(),
                            refusal: refusal.clone(),
                        },
                    }
                }),
        })
        .collect())
}

/// One recorded provider operation as a reclamation scan reads it: the
/// operation, when it was authorized, and every result claiming it.
///
/// Unlike [`ProviderOperation`] this states no single settled state, because
/// the question it answers is not "what did this operation resolve to?" —
/// which two rival results genuinely cannot answer — but "is anything still
/// standing on what this operation realized?", which they answer together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurveyedOperation {
    resolution: RecordId,
    provider: Name,
    authorized_at: ObservationTimestamp,
}

impl SurveyedOperation {
    /// The provider the operation authorized.
    #[must_use]
    pub const fn provider(&self) -> &Name {
        &self.provider
    }

    /// The authoritative operation.
    #[must_use]
    pub const fn resolution(&self) -> RecordId {
        self.resolution
    }

    /// When it was authorized.
    #[must_use]
    pub const fn authorized_at(&self) -> ObservationTimestamp {
        self.authorized_at
    }
}

/// One recorded result, kept beside its operation rather than folded into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurveyedResult {
    id: RecordId,
    resolution: RecordId,
    realization: Option<RealizationFacts>,
}

impl SurveyedResult {
    /// The durable identity of this result — what a Waking names.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The operation it claims.
    #[must_use]
    pub const fn resolution(&self) -> RecordId {
        self.resolution
    }

    /// What it says was realized, when it succeeded.
    #[must_use]
    pub const fn realization(&self) -> Option<&RealizationFacts> {
        self.realization.as_ref()
    }
}

/// Every recorded provider operation and result, read tolerantly.
///
/// [`provider_operations`] refuses three histories this deliberately keeps:
/// a result whose operation is not authoritative, two rival results claiming
/// one operation, and a body that would not decode. Each refusal is right for
/// the reader it protects — one asking what an operation resolved to must not
/// be handed a guess — and each is wrong for a reclamation scan, which asks
/// only whether anything still stands on realized content. A refusal there
/// would make one unreadable record freeze the whole verb, and rival results
/// are not even a difficulty: parallel results carry unique identities and pin
/// their own references, so the union of their Wakings is simply the evidence.
///
/// So the difficulties are *reported* rather than refused, and the caller is
/// obliged to be permissive about them: an unauthorized or undecodable record
/// is evidence a scan cannot rule out, and content it might explain is held.
///
/// The two lookups a scan makes of this — "which operation is this?" and "what
/// claims it?" — are answered from indices built once when the survey is read,
/// never by walking the history again. A reclamation sweep asks them once per
/// held cache entry, so a scan of the whole history per question would make
/// the cost of the sweep the product of the entries and the history rather
/// than their sum. The indices hold positions in the two vectors, so the read
/// order the sweep depends on is exactly the order they answer in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSurvey {
    operations: Vec<SurveyedOperation>,
    results: Vec<SurveyedResult>,
    unauthorized: Vec<RecordId>,
    undecodable: Vec<RecordId>,
    /// Where each authorized operation sits in `operations`.
    by_resolution: HashMap<RecordId, usize>,
    /// Where each operation's claimant results sit in `results`, in read
    /// order.
    by_claim: HashMap<RecordId, Vec<usize>>,
}

impl ProviderSurvey {
    /// Every operation whose authorization decoded.
    #[must_use]
    pub fn operations(&self) -> &[SurveyedOperation] {
        &self.operations
    }

    /// Every result whose body decoded, authoritative or not.
    #[must_use]
    pub fn results(&self) -> &[SurveyedResult] {
        &self.results
    }

    /// Every result naming an operation this history does not hold.
    #[must_use]
    pub fn unauthorized(&self) -> &[RecordId] {
        &self.unauthorized
    }

    /// Every body in either family that would not decode.
    #[must_use]
    pub fn undecodable(&self) -> &[RecordId] {
        &self.undecodable
    }

    /// The operation `resolution` names, when this history holds it.
    #[must_use]
    pub fn operation(&self, resolution: RecordId) -> Option<&SurveyedOperation> {
        self.by_resolution
            .get(&resolution)
            .and_then(|at| self.operations.get(*at))
    }

    /// Every result claiming `resolution` — all of them, rivals included.
    pub fn claimants(&self, resolution: RecordId) -> impl Iterator<Item = &SurveyedResult> {
        let claims: &[usize] = self.by_claim.get(&resolution).map_or(&[], Vec::as_slice);
        claims.iter().filter_map(|at| self.results.get(*at))
    }
}

/// Reads every recorded provider operation and result without refusing a
/// history that is merely difficult.
///
/// Composed from the same trusted reads [`provider_operations`] uses, through
/// the tolerant mode of the one family reader, so there is no second
/// traversal and no second decode table here. Nothing is written.
///
/// # Errors
///
/// Returns [`RecoveryFailure::Storage`] when the store could not answer at
/// all. Nothing else fails: an unauthorized result and an undecodable body are
/// both reported.
pub fn survey_provider_operations<P, R>(
    content: &ContentStore<P>,
    registry: &R,
) -> Result<ProviderSurvey, RecoveryFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let resolutions = tolerantly_recorded_family(
        content,
        registry,
        RecordKind::RuntimeResolution,
        RuntimeResolution::decode,
    )?;
    let results = tolerantly_recorded_family(
        content,
        registry,
        RecordKind::RuntimeResolutionResult,
        RuntimeResolutionResult::decode,
    )?;

    let operations: Vec<SurveyedOperation> = resolutions
        .decoded()
        .iter()
        .map(|resolution| SurveyedOperation {
            resolution: resolution.id(),
            provider: resolution.provider().clone(),
            authorized_at: resolution.authorized_at(),
        })
        .collect();
    let surveyed: Vec<SurveyedResult> = results
        .decoded()
        .iter()
        .map(|result| SurveyedResult {
            id: result.id(),
            resolution: result.resolution(),
            realization: result.realization().cloned(),
        })
        .collect();
    // Both indices are built here, once, and every later lookup is a hash of
    // one identity. The first position wins, matching the linear `find` this
    // replaced; two records of one family cannot share an identity anyway.
    let mut by_resolution: HashMap<RecordId, usize> = HashMap::new();
    for (at, operation) in operations.iter().enumerate() {
        by_resolution.entry(operation.resolution).or_insert(at);
    }
    let mut by_claim: HashMap<RecordId, Vec<usize>> = HashMap::new();
    for (at, result) in surveyed.iter().enumerate() {
        by_claim.entry(result.resolution).or_default().push(at);
    }
    let unauthorized = surveyed
        .iter()
        .filter(|result| !by_resolution.contains_key(&result.resolution))
        .map(|result| result.id)
        .collect();
    let mut undecodable = resolutions.undecodable().to_vec();
    undecodable.extend_from_slice(results.undecodable());

    Ok(ProviderSurvey {
        operations,
        results: surveyed,
        unauthorized,
        undecodable,
        by_resolution,
        by_claim,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_fixture::{
        QueuedProvider, ScatteredPathsRuntime, WholeTreeRuntime, name, refusal, text as stated,
    };
    use crate::runtime_realization::{RealizationIdentity, RealizationStrength};
    use giwri_domain::{ClockQuality, DigestDomain, RecordKind};
    use giwri_grammar::ConsumerRitualDocument;
    use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
    use giwri_store::AssumedDurable;
    use giwri_store::{
        Continue, DurabilityObservation, DurabilityObserver, FailPoint, MemoryObjectStore,
        MemoryRecordRegistry, RegistryFailPoint,
    };
    use std::sync::Arc;

    /// The token must prove the exact `RuntimeResolution`'s admission: a proof
    /// from some other transaction — however genuine — authorizes no provider
    /// work for this resolution. The secret layer holds the identical
    /// invariant for its Waking admission.
    #[test]
    #[should_panic(expected = "ProviderAuthority requires the exact RuntimeResolution admission")]
    fn an_unrelated_admission_grants_no_provider_authority() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let preserved = content
            .preserve(RuntimeResolution::DOMAIN, b"{\"schema\":1}")
            .expect("an available store");
        let mut transaction = registry.begin().expect("an open registry");
        transaction
            .admit(
                giwri_domain::RecordId::generate(RecordKind::RuntimeResolution),
                preserved,
            )
            .expect("a fresh identity");
        let admitted = transaction.finalize().expect("the admission is durable");
        let graph = crate::hermetic_provider::tests::bootstrap_graph();
        let _ = crate::runtime_realization::ProviderAuthority::granted(
            &admitted,
            giwri_domain::RecordId::generate(RecordKind::RuntimeResolution),
            effective_runtime(graph.ritual(), &name("only")).expect("declared Summon"),
        );
    }
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    /// One Ritual declaring one Runtime, so a test can hold the pinned
    /// definition R1 resolved rather than a name.
    fn graph(capabilities: &str) -> ValidatedConsumerRitual {
        let text = format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\nruntime.local.capabilities = [{capabilities}]\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        );
        let document = ConsumerRitualDocument::parse(&text).expect("the fixture must parse");
        ValidatedConsumerRitual::validate(document.into_plain().unwrap())
            .expect("the fixture must validate")
    }

    fn request(graph: &ValidatedConsumerRitual) -> ResolutionRequest<'_> {
        ResolutionRequest::new(
            effective_runtime(graph.ritual(), &name("only"))
                .expect("the fixture declares this Summon"),
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        )
    }

    fn observed() -> ObservationTimestamp {
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized)
    }

    /// An observer that stops the first registry transaction it sees at one
    /// named boundary, which is how a crash there is reproduced without one.
    #[derive(Debug)]
    struct StopOnce {
        point: RegistryFailPoint,
        armed: AtomicBool,
    }

    impl StopOnce {
        fn at(point: RegistryFailPoint) -> Arc<Self> {
            Arc::new(Self {
                point,
                armed: AtomicBool::new(true),
            })
        }
    }

    impl DurabilityObserver for StopOnce {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            if point == self.point && self.armed.swap(false, AtomicOrdering::SeqCst) {
                return Continue::Abort;
            }
            Continue::Proceed
        }
    }

    /// An observer that lets a stated number of Preserves complete and then
    /// stops the next one — which is how a crash between the two Preserves of
    /// one provider operation is reproduced without one.
    ///
    /// A logical Preserve crosses exactly one observed boundary of its own,
    /// [`FailPoint::BeforeAcknowledgement`], so counting crossings is counting
    /// Preserves.
    #[derive(Debug)]
    struct StopAfterPreserves {
        allowed: AtomicUsize,
        armed: AtomicBool,
    }

    impl StopAfterPreserves {
        fn allowing(preserves: usize) -> Arc<Self> {
            Arc::new(Self {
                allowed: AtomicUsize::new(preserves),
                armed: AtomicBool::new(true),
            })
        }
    }

    impl DurabilityObserver for StopAfterPreserves {
        fn reach(&self, point: FailPoint) -> Continue {
            assert_eq!(point, FailPoint::BeforeAcknowledgement);
            match self.allowed.load(AtomicOrdering::SeqCst) {
                0 if self.armed.swap(false, AtomicOrdering::SeqCst) => Continue::Abort,
                0 => Continue::Proceed,
                allowed => {
                    self.allowed.store(allowed - 1, AtomicOrdering::SeqCst);
                    Continue::Proceed
                }
            }
        }
    }

    fn encoded(bytes: Vec<u8>) -> String {
        String::from_utf8(bytes).expect("canonical bodies are UTF-8")
    }

    // -----------------------------------------------------------------------
    // The two bodies
    // -----------------------------------------------------------------------

    /// A resolution names the exact pinned definition its provider work is
    /// for, the authored name that selected it, and the context that
    /// authorized it — and never a Summon, because one resolution may support
    /// many.
    #[test]
    fn a_resolution_body_names_the_pinned_definition_and_its_authority() {
        let graph = graph("");
        let request = request(&graph);
        let resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            name("whole-tree-provider"),
            observed(),
        );

        let rendered = encoded(resolution.to_canonical_bytes());
        for expected in [
            format!(r#""id":"{}""#, resolution.id()),
            r#""runtime":"local""#.to_owned(),
            format!(r#""runtime_definition":"{}""#, request.runtime().identity()),
            r#""provider":"whole-tree-provider""#.to_owned(),
            format!(r#""continuation":"{}""#, request.continuation()),
            format!(r#""executor":"{}""#, request.executor()),
            r#""authorized_at":{"clock":"synchronized","utc_ms":1724700000000}"#.to_owned(),
            r#""schema":1"#.to_owned(),
        ] {
            assert!(
                rendered.contains(&expected),
                "missing {expected} in {rendered}"
            );
        }
        assert!(
            !rendered.contains("summon"),
            "a successful resolution may support many Summons, so it names none"
        );

        assert_eq!(resolution.id().kind(), RecordKind::RuntimeResolution);
        assert_eq!(
            RuntimeResolution::DOMAIN,
            DigestDomain::RuntimeResolution,
            "the historical observation identity and the body digest stay distinct"
        );
        assert_eq!(
            resolution.runtime_definition(),
            request.runtime().identity()
        );
        assert_eq!(
            RuntimeResolution::decode(&resolution.to_canonical_bytes()).expect("a body it wrote"),
            resolution
        );
        assert!(format!("{resolution:?}").contains("RuntimeResolution"));
    }

    /// A successful result states the realization at the provider's honest
    /// strength, and the non-secret provenance that explains what was
    /// obtained.
    #[test]
    fn a_resolved_result_body_states_the_realization_at_its_honest_strength() {
        let resolution = RecordId::generate(RecordKind::RuntimeResolution);
        let observed_at = observed();
        let result = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution,
            RealizationFacts::of(&WholeTreeRuntime::exactly("sha256:aaa", "/executor/local")),
            observed_at,
        );

        let rendered = encoded(result.to_canonical_bytes());
        for expected in [
            format!(r#""resolution":"{resolution}""#),
            r#""outcome":"resolved""#.to_owned(),
            r#""class":"whole-tree""#.to_owned(),
            r#""identity":{"identity":"sha256:aaa","strength":"strong"}"#.to_owned(),
            r#""platform":{"architecture":"x86_64","os":"linux"}"#.to_owned(),
            r#""provenance":{"source":"example.test/base:3"}"#.to_owned(),
        ] {
            assert!(
                rendered.contains(&expected),
                "missing {expected} in {rendered}"
            );
        }
        assert!(
            !rendered.contains("/executor/local"),
            "an executor-local unpack directory is not durable realization identity"
        );

        assert_eq!(result.resolution(), resolution);
        assert_eq!(result.observed_at(), observed_at);
        assert_eq!(result.id().kind(), RecordKind::RuntimeResolutionResult);
        assert_eq!(
            RuntimeResolutionResult::DOMAIN,
            DigestDomain::RuntimeResolutionResult
        );
        assert_eq!(
            result
                .realization()
                .expect("a resolved result describes one")
                .identity()
                .strength(),
            RealizationStrength::Strong
        );
        assert_eq!(
            RuntimeResolutionResult::decode(&result.to_canonical_bytes()).expect("a body it wrote"),
            result
        );
        assert!(format!("{result:?}").contains("RuntimeResolutionResult"));

        // A weak provider records weakly, and reading the body back never
        // recovers an identity the provider never claimed.
        let weak = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution,
            RealizationFacts::of(&ScatteredPathsRuntime::weakly_from(&["/opt/a"])),
            observed(),
        );
        let rendered = encoded(weak.to_canonical_bytes());
        assert!(rendered.contains(r#""identity":{"strength":"weak"}"#));
        assert_eq!(
            RuntimeResolutionResult::decode(&weak.to_canonical_bytes()).expect("a body it wrote"),
            weak
        );
        assert_eq!(
            weak.realization().expect("resolved").identity(),
            &RealizationIdentity::Weak
        );
    }

    /// A failed result carries the refusal and nothing that could be mistaken
    /// for a realization.
    #[test]
    fn a_failed_result_body_carries_the_refusal_and_no_realization() {
        let resolution = RecordId::generate(RecordKind::RuntimeResolution);
        let result = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution,
            refusal("source_unreachable"),
            observed(),
        );

        let rendered = encoded(result.to_canonical_bytes());
        assert!(rendered.contains(r#""outcome":"failed""#));
        assert!(rendered.contains(r#""failure":{"code":"source_unreachable""#));
        assert!(
            !rendered.contains("realization"),
            "absent rather than null: a failure obtained nothing to describe"
        );
        assert!(result.realization().is_none());
        assert_eq!(result.outcome().keyword(), "failed");
        assert_eq!(
            RuntimeResolutionResult::decode(&result.to_canonical_bytes()).expect("a body it wrote"),
            result
        );
    }

    /// Both outcomes may name the exact input a provider was handed. A body
    /// that names none is byte-identical to one written before the member
    /// existed, and a named input survives a decode on either arm.
    #[test]
    fn a_provider_input_is_named_by_either_outcome_and_its_absence_is_unchanged() {
        let resolution = RecordId::generate(RecordKind::RuntimeResolution);
        let input = ContentDigest::compute(DigestDomain::FileContent, b"rendered");

        let refused = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution,
            refusal("unrealized").given(input),
            observed(),
        );
        let rendered = encoded(refused.to_canonical_bytes());
        assert!(
            rendered.contains(&format!(r#""provider_input":"{input}""#)),
            "{rendered}"
        );
        let decoded = RuntimeResolutionResult::decode(&refused.to_canonical_bytes())
            .expect("a body it wrote");
        assert_eq!(decoded, refused);
        assert!(
            matches!(decoded.outcome(), ResolutionOutcome::Failed(read_back)
                if read_back.provider_input() == Some(input)),
            "a refusal reads back as one, naming its input"
        );

        let resolved = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution,
            RealizationFacts::of(&WholeTreeRuntime::exactly("sha256:aaa", "/held").given(input)),
            observed(),
        );
        let decoded = RuntimeResolutionResult::decode(&resolved.to_canonical_bytes())
            .expect("a body it wrote");
        assert_eq!(decoded, resolved);
        assert_eq!(
            decoded
                .realization()
                .and_then(RealizationFacts::provider_input),
            Some(input)
        );

        // Absent on both arms when nothing was given, so every body written
        // before the member existed is the body written now.
        let plain = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution,
            refusal("unrealized"),
            observed(),
        );
        assert!(!encoded(plain.to_canonical_bytes()).contains("provider_input"));
        assert_eq!(
            RealizationFacts::of(&WholeTreeRuntime::exactly("sha256:aaa", "/held"))
                .provider_input(),
            None
        );

        // A member that is present must be an identity.
        let malformed =
            encoded(refused.to_canonical_bytes()).replace(&input.to_string(), "not-a-digest");
        assert!(RuntimeResolutionResult::decode(malformed.as_bytes()).is_err());
    }

    /// A body this build cannot read is refused rather than interpreted.
    #[test]
    fn a_body_that_does_not_decode_is_refused_by_the_member_it_failed_on() {
        let graph = graph("");
        let request = request(&graph);
        let resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            name("p"),
            observed(),
        );
        let body = encoded(resolution.to_canonical_bytes());

        for (broken, member) in [
            (
                body.replace(r#""provider":"p""#, r#""provider":"p.q""#),
                "provider",
            ),
            (
                body.replace(r#""runtime":"local""#, r#""runtime":"lo cal""#),
                "runtime",
            ),
        ] {
            let refused = RuntimeResolution::decode(broken.as_bytes())
                .expect_err("a member no vocabulary admits");
            assert!(refused.to_string().contains(member), "{refused}");
        }
        assert!(RuntimeResolution::decode(b"not canonical json").is_err());

        let result = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution.id(),
            refusal("gone"),
            observed(),
        );
        let body = encoded(result.to_canonical_bytes());
        let refused = RuntimeResolutionResult::decode(
            body.replace(r#""outcome":"failed""#, r#""outcome":"maybe""#)
                .as_bytes(),
        )
        .expect_err("an outcome this build does not implement");
        assert!(refused.to_string().contains("outcome"), "{refused}");

        // An outcome that promises an arm the body does not carry is a body
        // that contradicts itself.
        let missing = RuntimeResolutionResult::decode(
            body.replace(r#""outcome":"failed""#, r#""outcome":"resolved""#)
                .as_bytes(),
        )
        .expect_err("a resolved outcome with no realization");
        assert!(missing.to_string().contains("realization"), "{missing}");
    }

    /// The provider-stated facts a body carries are read back through the same
    /// vocabularies that wrote them, and a body stating something no
    /// vocabulary admits is refused at the member that stated it.
    #[test]
    fn provider_stated_facts_are_read_back_only_as_what_may_be_stated() {
        let resolved = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            RecordId::generate(RecordKind::RuntimeResolution),
            RealizationFacts::of(&WholeTreeRuntime::exactly("sha256:aaa", "/local")),
            observed(),
        );
        let body = encoded(resolved.to_canonical_bytes());

        for (broken, member) in [
            // A fact name that is not a name.
            (
                body.replace(r#""os":"linux""#, r#""o s":"linux""#),
                "platform",
            ),
            // A fact value that is not a stated value.
            (body.replace(r#""os":"linux""#, r#""os":7"#), "platform"),
            (body.replace(r#""os":"linux""#, r#""os":"""#), "platform"),
            // A realization class that is not a name.
            (
                body.replace(r#""class":"whole-tree""#, r#""class":"whole tree""#),
                "class",
            ),
            // A strength this build does not implement.
            (
                body.replace(r#""strength":"strong""#, r#""strength":"probable""#),
                "strength",
            ),
            // A strong identity that says nothing is not an identity.
            (
                body.replace(r#""identity":"sha256:aaa""#, r#""identity":"""#),
                "identity",
            ),
            // And the same refusal on the other stated-fact set.
            (
                body.replace(r#""source":"example.test/base:3""#, r#""source":[]"#),
                "provenance",
            ),
            // A member that is not the object its family states.
            (
                body.replace(
                    r#""identity":{"identity":"sha256:aaa","strength":"strong"}"#,
                    r#""identity":7"#,
                ),
                "identity",
            ),
            (
                body.replace(
                    r#""platform":{"architecture":"x86_64","os":"linux"}"#,
                    r#""platform":7"#,
                ),
                "platform",
            ),
            (
                body.replace(
                    r#""provenance":{"source":"example.test/base:3"}"#,
                    r#""provenance":7"#,
                ),
                "provenance",
            ),
        ] {
            let refused = RuntimeResolutionResult::decode(broken.as_bytes())
                .expect_err("a member no vocabulary admits");
            assert!(refused.to_string().contains(member), "{refused}");
        }

        let failed = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            RecordId::generate(RecordKind::RuntimeResolution),
            refusal("gone"),
            observed(),
        );
        let failed = encoded(failed.to_canonical_bytes());
        for (broken, member) in [
            (
                failed.replace(r#""code":"gone""#, r#""code":"g one""#),
                "code",
            ),
            (
                failed.replace(
                    r#""attempted":"example.test/base@sha256:...""#,
                    r#""attempted":7"#,
                ),
                "provenance",
            ),
            (
                failed.replace(
                    r#""provenance":{"attempted":"example.test/base@sha256:..."}"#,
                    r#""provenance":7"#,
                ),
                "provenance",
            ),
        ] {
            let refused = RuntimeResolutionResult::decode(broken.as_bytes())
                .expect_err("a member no vocabulary admits");
            assert!(refused.to_string().contains(member), "{refused}");
        }
    }

    // -----------------------------------------------------------------------
    // Authority before provider activity
    // -----------------------------------------------------------------------

    /// The ordering law, enforced by construction: a provider cannot be asked
    /// for anything without an authority, and an authority does not exist
    /// until the resolution's admission has finalized.
    #[test]
    fn provider_work_cannot_begin_before_the_resolution_is_durable() {
        for point in [
            RegistryFailPoint::BeforeTransaction,
            RegistryFailPoint::MidTransaction,
            RegistryFailPoint::BeforeFinalizationBarrier,
        ] {
            let store = store();
            let registry =
                MemoryRecordRegistry::observed_by(DurabilityObservation::by(StopOnce::at(point)));
            let graph = graph("");
            let provider = QueuedProvider::answering(
                "whole-tree-provider",
                [Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local"))],
            );

            let interrupted = resolve_runtime(
                &store,
                &registry,
                &provider,
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .expect_err("the resolution never became authoritative");
            assert!(matches!(interrupted, RuntimeResolutionError::Storage(_)));
            assert!(
                interrupted.refusal().is_none(),
                "a storage failure is no refusal"
            );
            assert_eq!(
                provider.asked(),
                0,
                "provider work that may be externally observable began without authority"
            );
            assert_eq!(
                registry
                    .enumerate(Some(RecordKind::RuntimeResolution))
                    .expect("the registry answers"),
                [] as [giwri_store::RegisteredRecord; 0]
            );
        }
    }

    /// The authority a completed admission grants names exactly the operation
    /// that admission made durable, and carries the pinned definition a
    /// provider is to realize.
    #[test]
    fn the_admission_that_finalized_is_what_grants_the_authority() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let request = request(&graph);
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local"))],
        );

        let (recorded, authority) =
            record_runtime_resolution(&store, &registry, &provider, &request, observed())
                .expect("the resolution became authoritative");

        assert_eq!(authority.resolution(), recorded.id());
        assert_eq!(
            authority.runtime().identity(),
            recorded.runtime_definition()
        );
        assert_eq!(recorded.provider(), &name("whole-tree-provider"));
        assert_eq!(recorded.runtime(), &name("local"));
        assert_eq!(recorded.continuation(), request.continuation());
        assert_eq!(recorded.executor(), request.executor());
        assert!(
            registry
                .lookup(recorded.id())
                .expect("the registry answers")
                .is_some(),
            "the authority exists because the admission did"
        );
        assert!(provider.realize(&authority).is_ok());
        assert!(format!("{authority:?}").contains("ProviderAuthority"));
    }

    // -----------------------------------------------------------------------
    // Results, and what a failure does not create
    // -----------------------------------------------------------------------

    /// A successful operation records both facts durably and hands back the
    /// realization the executor now holds.
    #[test]
    fn a_successful_operation_records_both_facts_and_holds_the_realization() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let request = request(&graph);
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local"))],
        );

        let obtained = resolve_runtime(
            &store,
            &registry,
            &provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect("the provider answered");

        assert_eq!(provider.asked(), 1);
        assert_eq!(
            obtained.result().kind(),
            RecordKind::RuntimeResolutionResult
        );
        assert_eq!(obtained.runtime_definition(), request.runtime().identity());
        assert_eq!(
            obtained.realization().identity(),
            &RealizationIdentity::Strong(stated("sha256:aaa"))
        );

        let operations = provider_operations(&store, &registry).expect("a readable history");
        assert_eq!(operations.len(), 1);
        assert_eq!(
            operations[0].runtime_definition(),
            request.runtime().identity()
        );
        assert!(operations[0].state().authorizes_waking());
        assert!(!operations[0].state().proves_payload_ran());
        assert_eq!(operations[0].state().keyword(), "resolved");
        assert_ne!(operations[0].to_string(), "");
        assert!(format!("{:?}", operations[0]).contains("ProviderOperation"));
    }

    /// A refusal is a durable known result, and it creates no Waking: the
    /// engine never reaches the point at which one could be authorized.
    #[test]
    fn a_failed_result_is_durable_and_creates_no_waking() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let provider: QueuedProvider<WholeTreeRuntime> =
            QueuedProvider::answering("whole-tree-provider", [Err(refusal("source_unreachable"))]);

        let refused = resolve_runtime(
            &store,
            &registry,
            &provider,
            &request(&graph),
            ClockQuality::Synchronized,
        )
        .expect_err("the provider refused");
        assert!(
            matches!(
                &refused,
                RuntimeResolutionError::Refused { result, refusal }
                    if result.kind() == RecordKind::RuntimeResolutionResult
                        && refusal.code() == &name("source_unreachable")
            ),
            "a refusal is a durable known result, not a storage failure: {refused}"
        );
        assert!(refused.to_string().contains("source_unreachable"));
        assert!(std::error::Error::source(&refused).is_none());
        let explained = RuntimeResolutionError::Refused {
            result: RecordId::generate(RecordKind::RuntimeResolutionResult),
            refusal: ProviderRefusal::new(
                name("source_unreachable"),
                crate::runtime_realization::ProviderFacts::stating([(
                    name("detail"),
                    crate::runtime_realization::ProviderText::new("no route").unwrap(),
                )]),
            ),
        };
        assert!(
            explained
                .to_string()
                .contains("'source_unreachable' (no route), recorded as")
        );

        let operations = provider_operations(&store, &registry).expect("a readable history");
        assert_eq!(operations[0].state().keyword(), "failed");
        assert_eq!(
            operations[0].resolution().kind(),
            RecordKind::RuntimeResolution
        );
        assert!(operations[0].to_string().contains("refused with"));
        assert!(
            !operations[0].state().authorizes_waking(),
            "no Waking may be authorized without a successful result"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Waking))
                .expect("the registry answers"),
            [] as [giwri_store::RegisteredRecord; 0]
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .expect("the registry answers"),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }

    // -----------------------------------------------------------------------
    // Provider ambiguity is not Waking ambiguity
    // -----------------------------------------------------------------------

    /// A resolution with no result proves that no workflow payload ran.
    /// Recovery reports the provider operation as ambiguous, fabricates no
    /// result, and creates no Waking — and the Summon's `ambiguous_retry`
    /// policy is not consulted, which is why the state is identical under both
    /// authorities that would derive it differently.
    #[test]
    fn a_resolution_without_a_result_is_provider_ambiguity_and_nothing_else() {
        for capabilities in ["", "\"network\""] {
            let store = store();
            let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
                StopOnce::at(RegistryFailPoint::BeforeAcknowledgement),
            ));
            let graph = graph(capabilities);
            let provider = QueuedProvider::answering(
                "whole-tree-provider",
                [Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local"))],
            );

            let interrupted = resolve_runtime(
                &store,
                &registry,
                &provider,
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .expect_err("the acknowledgement never arrived");
            assert!(matches!(interrupted, RuntimeResolutionError::Storage(_)));
            assert_eq!(provider.asked(), 0);

            let operations = provider_operations(&store, &registry).expect("a readable history");
            assert_eq!(operations.len(), 1, "the admission is durable");
            assert_eq!(operations[0].state(), &ProviderOperationState::Ambiguous);
            assert_eq!(operations[0].state().keyword(), "ambiguous");
            assert!(
                operations[0]
                    .to_string()
                    .contains("no workflow payload ran")
            );
            assert!(
                std::error::Error::source(&interrupted).is_some(),
                "a storage failure explains itself through the store's own error"
            );
            assert_ne!(interrupted.to_string(), "");
            assert!(
                !operations[0].state().proves_payload_ran(),
                "an ambiguous provider operation is never evidence that a payload ran"
            );
            assert!(!operations[0].state().authorizes_waking());
            assert!(
                registry
                    .enumerate(Some(RecordKind::RuntimeResolutionResult))
                    .expect("the registry answers")
                    .is_empty(),
                "recovery must not fabricate the result the operation never reported"
            );
            assert_eq!(
                registry
                    .enumerate(Some(RecordKind::Waking))
                    .expect("the registry answers"),
                [] as [giwri_store::RegisteredRecord; 0]
            );
        }
    }

    /// A result whose resolution is not authoritative is provider work done
    /// under authority the recovered state does not hold.
    #[test]
    fn a_result_without_its_resolution_is_refused_rather_than_explained() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let result = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            RecordId::generate(RecordKind::RuntimeResolution),
            refusal("gone"),
            observed(),
        );
        record_runtime_resolution_result(&store, &registry, &result).expect("it recorded");

        let refused =
            provider_operations(&store, &registry).expect_err("its authority is not there");
        assert!(matches!(
            refused,
            ProviderRecoveryError::Unauthorized { .. }
        ));
        assert!(refused.to_string().contains(&result.id().to_string()));
        assert!(format!("{refused:?}").contains("Unauthorized"));
        assert!(std::error::Error::source(&refused).is_none());
    }

    /// One operation, two distinct results: resolved beside failed, or two
    /// realizations. Neither is history recovery may choose from, so the
    /// whole history is refused rather than the first-enumerated result
    /// winning silently.
    #[test]
    fn two_distinct_results_for_one_resolution_are_contradictory_history() {
        type Make<'a> = &'a dyn Fn(RecordId) -> RuntimeResolutionResult;
        let resolved = |resolution: RecordId| {
            RuntimeResolutionResult::resolved(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                resolution,
                RealizationFacts::of(&WholeTreeRuntime::exactly("sha256:aaa", "/local")),
                observed(),
            )
        };
        let other_realization = |resolution: RecordId| {
            RuntimeResolutionResult::resolved(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                resolution,
                RealizationFacts::of(&WholeTreeRuntime::exactly("sha256:bbb", "/local")),
                observed(),
            )
        };
        let failed = |resolution: RecordId| {
            RuntimeResolutionResult::failed(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                resolution,
                refusal("gone"),
                observed(),
            )
        };
        let pairs: [(&str, Make<'_>, Make<'_>); 3] = [
            ("resolved beside failed", &resolved, &failed),
            ("two distinct realizations", &resolved, &other_realization),
            (
                "the same realization twice, as two observations",
                &resolved,
                &resolved,
            ),
        ];
        for (case, first, second) in pairs {
            let store = store();
            let registry = MemoryRecordRegistry::new();
            let graph = graph("");
            let provider = QueuedProvider::<WholeTreeRuntime>::answering("whole-tree-provider", []);
            let (resolution, _authority) = record_runtime_resolution(
                &store,
                &registry,
                &provider,
                &request(&graph),
                observed(),
            )
            .expect("the operation is authorized");
            let first = first(resolution.id());
            let second = second(resolution.id());
            record_runtime_resolution_result(&store, &registry, &first).expect("recorded");
            record_runtime_resolution_result(&store, &registry, &second).expect("recorded");

            let refused = provider_operations(&store, &registry)
                .expect_err(&format!("{case} is contradictory history"));
            assert!(
                matches!(
                    &refused,
                    ProviderRecoveryError::Contradictory { resolution: claimed, results }
                        if *claimed == resolution.id()
                            && results.len() == 2
                            && results.contains(&first.id())
                            && results.contains(&second.id())
                ),
                "{case}: expected both results named as contradictory, got {refused:?}"
            );
            let rendered = refused.to_string();
            assert!(rendered.contains("2 results"), "{rendered}");
            assert!(rendered.contains(&first.id().to_string()));
            assert!(rendered.contains("cannot truthfully report more than one result"));
            assert!(std::error::Error::source(&refused).is_none());
        }
    }

    /// Recording one result twice is one result: the registry converges the
    /// identity, and recovery sees exactly one claimant.
    #[test]
    fn the_same_result_recorded_twice_converges_to_one_result() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let provider = QueuedProvider::<WholeTreeRuntime>::answering("whole-tree-provider", []);
        let (resolution, _authority) =
            record_runtime_resolution(&store, &registry, &provider, &request(&graph), observed())
                .expect("authorized");
        let result = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution.id(),
            refusal("gone"),
            observed(),
        );
        record_runtime_resolution_result(&store, &registry, &result).expect("recorded");
        record_runtime_resolution_result(&store, &registry, &result).expect("converges");

        let operations = provider_operations(&store, &registry).expect("one result is one result");
        assert_eq!(operations.len(), 1);
        assert!(matches!(
            operations[0].state(),
            ProviderOperationState::Failed { result: id, .. } if *id == result.id()
        ));
    }

    /// A record body that will not decode stops recovery rather than being
    /// interpreted generously — in either family.
    #[test]
    fn an_undecodable_body_stops_recovery() {
        /// Admits `bytes` under a fresh identity of `kind`, as an admission
        /// whose body this build cannot read.
        fn admit_unreadable(store: &Store, registry: &MemoryRecordRegistry, kind: RecordKind) {
            let preserved = store
                .preserve(
                    if kind == RecordKind::RuntimeResolution {
                        RuntimeResolution::DOMAIN
                    } else {
                        RuntimeResolutionResult::DOMAIN
                    },
                    b"not a canonical record body",
                )
                .expect("the bytes are preserved as residue");
            let mut transaction = registry.begin().expect("a transaction");
            transaction
                .admit(RecordId::generate(kind), preserved)
                .expect("the admission staged");
            transaction.finalize().expect("it finalized");
        }

        for kind in [
            RecordKind::RuntimeResolution,
            RecordKind::RuntimeResolutionResult,
        ] {
            let store = store();
            let registry = MemoryRecordRegistry::new();
            admit_unreadable(&store, &registry, kind);

            let refused =
                provider_operations(&store, &registry).expect_err("the body will not read");
            assert!(matches!(refused, ProviderRecoveryError::Recovery(_)));
            assert!(refused.to_string().contains("could not be read"));
            assert!(std::error::Error::source(&refused).is_some());
        }
    }

    // -----------------------------------------------------------------------
    // Local reuse
    // -----------------------------------------------------------------------

    /// One successful result supports many Wakings while its realization
    /// remains locally available, and the provider is not asked again.
    #[test]
    fn many_wakings_reuse_one_locally_available_result() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local"))],
        );
        let mut held = HeldRuntimes::new();

        let mut results = Vec::new();
        let mut acquisitions = Vec::new();
        for _ in 0..5_u8 {
            let (acquisition, runtime) = held
                .obtain(
                    &store,
                    &registry,
                    &provider,
                    &request(&graph),
                    ClockQuality::Synchronized,
                )
                .expect("the realization is available");
            results.push(runtime.result());
            acquisitions.push(acquisition);
        }

        assert_eq!(provider.asked(), 1, "provider work was repeated needlessly");
        assert!(results.windows(2).all(|pair| pair[0] == pair[1]));
        assert_eq!(acquisitions[0], RuntimeAcquisition::Resolved);
        assert!(
            acquisitions[1..]
                .iter()
                .all(|acquisition| *acquisition == RuntimeAcquisition::Reused)
        );
        assert_eq!(acquisitions[0].keyword(), "resolved");
        assert_eq!(acquisitions[1].keyword(), "reused");
        assert_eq!(
            registry
                .enumerate(None)
                .expect("the registry answers")
                .len(),
            2,
            "one resolution and one result explain all five Wakings"
        );
    }

    /// A realization the executor no longer holds is re-resolved from the
    /// pinned Runtime definition. A deliberately mutable source may truthfully
    /// resolve to a different realization, and the engine records the
    /// difference rather than hiding it.
    #[test]
    fn a_lost_realization_is_re_resolved_from_the_pinned_definition() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [
                Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local/first")),
                Ok(WholeTreeRuntime::exactly("sha256:bbb", "/local/second")),
            ],
        );
        let mut held = HeldRuntimes::new();

        let (first_result, first_definition, first_identity) = {
            let (_, first) = held
                .obtain(
                    &store,
                    &registry,
                    &provider,
                    &request(&graph),
                    ClockQuality::Synchronized,
                )
                .expect("the provider answered");
            (
                first.result(),
                first.runtime_definition(),
                first.realization().identity().clone(),
            )
        };

        provider.holding(false);
        let (acquisition, second) = held
            .obtain(
                &store,
                &registry,
                &provider,
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .expect("the provider answered again");

        assert_eq!(acquisition, RuntimeAcquisition::Resolved);
        assert_eq!(provider.asked(), 2);
        assert_ne!(second.result(), first_result);
        assert_eq!(
            second.runtime_definition(),
            first_definition,
            "the new operation begins from the same pinned definition"
        );
        assert_ne!(
            second.realization().identity(),
            &first_identity,
            "a mutable source may truthfully resolve to a different realization"
        );
        assert!(
            !first_identity.establishes_equivalence(second.realization().identity()),
            "two attempts under different realizations are not one environment"
        );

        let operations = provider_operations(&store, &registry).expect("a readable history");
        assert_eq!(operations.len(), 2);
        assert!(
            operations
                .iter()
                .all(|operation| operation.state().authorizes_waking())
        );
    }

    /// An immutable source that cannot be realized again fails truthfully
    /// rather than resolving to something else, and the executor is left
    /// holding nothing.
    #[test]
    fn an_immutable_source_that_cannot_be_reproduced_fails_truthfully() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [
                Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local")),
                Err(refusal("digest_unavailable")),
            ],
        );
        let mut held = HeldRuntimes::new();

        held.obtain(
            &store,
            &registry,
            &provider,
            &request(&graph),
            ClockQuality::Synchronized,
        )
        .expect("the provider answered");
        provider.holding(false);

        let refused = held
            .obtain(
                &store,
                &registry,
                &provider,
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .expect_err("the immutable source could not be realized again");
        assert!(matches!(refused, RuntimeResolutionError::Refused { .. }));

        let recovered = held
            .obtain(
                &store,
                &registry,
                &QueuedProvider::answering(
                    "whole-tree-provider",
                    [Ok(WholeTreeRuntime::exactly("sha256:ccc", "/local"))],
                ),
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .map(|(acquisition, _)| acquisition)
            .expect("a later provider could realize the definition again");
        assert_eq!(
            recovered,
            RuntimeAcquisition::Resolved,
            "the unavailable realization was released rather than kept as a fiction"
        );
    }

    /// The reuse seam is keyed by the pinned Runtime definition, so two
    /// Summons under different environment contracts never share one
    /// realization.
    #[test]
    fn a_realization_is_reused_only_under_the_definition_it_was_obtained_for() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let inert = graph("");
        let effectful = graph("\"network\"");
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [
                Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local")),
                Ok(WholeTreeRuntime::exactly("sha256:bbb", "/local")),
            ],
        );
        let mut held = HeldRuntimes::new();

        let inert_request = request(&inert);
        let effectful_request = request(&effectful);
        assert_ne!(
            inert_request.runtime().identity(),
            effectful_request.runtime().identity()
        );

        let first_result = held
            .obtain(
                &store,
                &registry,
                &provider,
                &inert_request,
                ClockQuality::Synchronized,
            )
            .map(|(_, first)| first.result())
            .expect("the provider answered");
        let (acquisition, second) = held
            .obtain(
                &store,
                &registry,
                &provider,
                &effectful_request,
                ClockQuality::Synchronized,
            )
            .expect("the provider answered");

        assert_eq!(acquisition, RuntimeAcquisition::Resolved);
        assert_ne!(second.result(), first_result);
        assert_eq!(provider.asked(), 2);

        // A second executor holds nothing, and is not wrong about anything: it
        // performs its own authoritative operation.
        assert!(
            HeldRuntimes::<WholeTreeRuntime>::default()
                .obtain(
                    &store,
                    &registry,
                    &QueuedProvider::answering(
                        "whole-tree-provider",
                        [Ok(WholeTreeRuntime::exactly("sha256:ddd", "/local"))],
                    ),
                    &inert_request,
                    ClockQuality::Synchronized,
                )
                .is_ok()
        );
    }

    /// An interrupted resolution admission never reaches the provider, and
    /// leaves the executor holding nothing.
    #[test]
    fn an_interrupted_resolution_admission_never_reaches_the_provider() {
        let store = store();
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(StopOnce::at(
            RegistryFailPoint::AfterFinalizationBarrier,
        )));
        let graph = graph("");
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local"))],
        );
        let mut held = HeldRuntimes::new();

        let interrupted = held
            .obtain(
                &store,
                &registry,
                &provider,
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .expect_err("the resolution's own admission was interrupted");
        assert!(matches!(interrupted, RuntimeResolutionError::Storage(_)));
        assert_eq!(provider.asked(), 0);
    }

    /// The window nothing closes: provider work happened, and the result could
    /// not be made durable. The operation is ambiguous, the executor holds
    /// nothing, and no Waking exists — but unlike an ambiguous Waking, this
    /// still proves no workflow payload ran.
    #[test]
    fn provider_work_whose_result_cannot_be_preserved_leaves_provider_ambiguity() {
        // The first Preserve of the operation is the resolution's, so allowing
        // exactly one stops the result's.
        let observer = StopAfterPreserves::allowing(1);
        let store = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            DurabilityObservation::by(observer),
        );
        let registry = MemoryRecordRegistry::new();
        let graph = graph("");
        let provider = QueuedProvider::answering(
            "whole-tree-provider",
            [Ok(WholeTreeRuntime::exactly("sha256:aaa", "/local"))],
        );
        let mut held = HeldRuntimes::new();

        let interrupted = held
            .obtain(
                &store,
                &registry,
                &provider,
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .expect_err("the result body never became durable");
        assert!(matches!(interrupted, RuntimeResolutionError::Storage(_)));
        assert_eq!(
            provider.asked(),
            1,
            "the provider had authority, and used it"
        );

        let operations = provider_operations(&store, &registry).expect("a readable history");
        assert_eq!(operations[0].state(), &ProviderOperationState::Ambiguous);
        assert!(!operations[0].state().proves_payload_ran());
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Waking))
                .expect("the registry answers"),
            [] as [giwri_store::RegisteredRecord; 0]
        );

        // Nothing unexplainable is held: the next question performs a new
        // authoritative operation rather than reusing a realization whose
        // result was never recorded.
        let acquisition = held
            .obtain(
                &store,
                &registry,
                &QueuedProvider::answering(
                    "whole-tree-provider",
                    [Ok(WholeTreeRuntime::exactly("sha256:bbb", "/local"))],
                ),
                &request(&graph),
                ClockQuality::Synchronized,
            )
            .map(|(acquisition, _)| acquisition)
            .expect("the provider answered");
        assert_eq!(acquisition, RuntimeAcquisition::Resolved);
    }

    /// The tolerant survey keeps exactly the three histories
    /// [`provider_operations`] refuses, and reports each as itself.
    #[test]
    fn the_tolerant_survey_reports_rivalry_unauthorized_work_and_unreadable_bodies() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let realization = WholeTreeRuntime::exactly("one", "/held");

        let (resolution, _) = record_runtime_resolution(
            &content,
            &registry,
            &QueuedProvider::answering("held", vec![Ok(realization.clone())]),
            &ResolutionRequest::new(
                crate::runtime_fixture::any_effective_runtime(),
                ExecutionContinuationId::generate(),
                ExecutorInstanceId::generate(),
            ),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        )
        .expect("the authorization is durable");

        // Two rival results for one operation, which `provider_operations`
        // refuses outright.
        for _ in 0..2 {
            let result = RuntimeResolutionResult::resolved(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                resolution.id(),
                RealizationFacts::of(&realization),
                ObservationTimestamp::new(1_724_700_001_000, ClockQuality::Synchronized),
            );
            record_runtime_resolution_result(&content, &registry, &result)
                .expect("the result is durable");
        }
        // One result whose authorization is not here at all.
        let orphan = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            RecordId::generate(RecordKind::RuntimeResolution),
            RealizationFacts::of(&realization),
            ObservationTimestamp::new(1_724_700_002_000, ClockQuality::Synchronized),
        );
        record_runtime_resolution_result(&content, &registry, &orphan)
            .expect("the result is durable");
        // And one body this build cannot read.
        let broken = RecordId::generate(RecordKind::RuntimeResolution);
        let preserved = content
            .preserve(RuntimeResolution::DOMAIN, b"{\"schema\":1}")
            .expect("an available store");
        let mut transaction = registry.begin().expect("an open registry");
        transaction
            .admit(broken, preserved)
            .expect("a fresh identity");
        transaction.finalize().expect("the admission is durable");

        assert!(
            provider_operations(&content, &registry).is_err(),
            "the strict reader still refuses this history"
        );

        let survey = survey_provider_operations(&content, &registry).expect("the survey reads");
        assert_eq!(
            survey.operations().len(),
            1,
            "the unreadable one is not one"
        );
        assert_eq!(
            survey
                .operation(resolution.id())
                .map(SurveyedOperation::authorized_at),
            Some(ObservationTimestamp::new(
                1_724_700_000_000,
                ClockQuality::Synchronized
            ))
        );
        assert_eq!(survey.operations()[0].resolution(), resolution.id());
        assert_eq!(survey.operations()[0].provider(), &name("held"));
        assert_eq!(survey.claimants(resolution.id()).count(), 2);
        assert!(
            survey
                .claimants(resolution.id())
                .all(|claimant| claimant.realization().is_some()
                    && claimant.resolution() == resolution.id())
        );
        assert_eq!(survey.unauthorized(), &[orphan.id()]);
        assert_eq!(survey.undecodable(), &[broken]);
        assert_eq!(survey.results().len(), 3);
        assert_eq!(survey.operation(broken), None);
        assert_eq!(survey.clone(), survey);
        assert!(format!("{survey:?}").contains("ProviderSurvey"));
    }
}
