//! The durable fact that an Activation's immutable inputs could not all be
//! true, and the terminal disposition it determines.
//!
//! `docs/state-transition-and-dataflow-semantics.md` §4.2:
//!
//! > GIWRI records a durable input-conflict fact and terminalizes the Activation
//! > as `input_conflicted`. The conflict fact preserves the exact participating
//! > source references/source classes, target paths, access semantics,
//! > immutable values, and a deterministic overlap witness sufficient for
//! > `--why` and later analysis.
//!
//! [`OverlapWitness`] is that witness, and its determinism is a property of what
//! it is allowed to contain. Every field is either declared in the pinned
//! definition, recorded by a predecessor, or derived from immutable content:
//! source classes, slots, targets, access, provenance record identities, node
//! kinds, and content digests. No wall clock, no scheduler position, no
//! iteration order of a hash container, no identity minted while resolving.
//! Two replicas handed the same operands write the same witness bytes.
//!
//! The fact record that *carries* the witness has its own `UUIDv7`, because it
//! is an independently created historical observation — so
//! [`OverlapWitness::to_canonical_bytes`] is the byte-stable artifact, and
//! [`InputConflictFact::to_canonical_bytes`] is the record body that embeds it.
//!
//! # One transaction, two records, no Waking
//!
//! `docs/control-execution-semantics.md`: "An input conflict instead records its
//! conflict evidence and `input_conflicted` terminal disposition atomically,
//! without a `WakingResult`." [`record_input_conflict`] is the only way to
//! record either, and it admits exactly those two identities in one registry
//! transaction. There is no argument through which a Waking could enter, and no
//! path by which one of the pair could become authoritative alone.
//!
//! Recovery reads the resulting state unambiguously: an Activation carrying a
//! conflict fact and an `input_conflicted` disposition had no physical attempt,
//! so no Waking is expected and none may be retried. §6: "An `input_conflicted`
//! Activation has no Waking and therefore nothing to retry."
//!
//! # The disposition body is deliberately minimal
//!
//! [`TerminalDisposition`] states which Activation reached which member of the
//! closed disposition vocabulary, and nothing else. It is the shape every
//! terminal disposition uses — S13's execution-failure, contract-failure, skip,
//! and abandonment dispositions are this record with another
//! [`Disposition`] in it, not a new family. Anything specific to *how* a
//! particular disposition was reached belongs to the record that determined it
//! (a `WakingResult`, or the conflict fact here), never to the disposition.

use giwri_domain::CanonicalJson;
use giwri_domain::{
    ActivationId, DigestDomain, ExecutionContinuationId, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::Disposition;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction,
};
use std::fmt;

use crate::input_resolution::{InputResolutionError, ResolvedInput};
use crate::projection::Overlap;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, activation_observation_members, body, current_timestamp, member,
    optional_timestamp, parsed, record_identity,
};

/// One contradiction, and the two declared inputs that could not both hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WitnessedOverlap {
    first: ResolvedInput,
    second: ResolvedInput,
    overlap: Overlap,
}

impl WitnessedOverlap {
    #[must_use]
    pub const fn new(first: ResolvedInput, second: ResolvedInput, overlap: Overlap) -> Self {
        Self {
            first,
            second,
            overlap,
        }
    }

    /// The earlier participant in canonical order.
    #[must_use]
    pub const fn first(&self) -> &ResolvedInput {
        &self.first
    }

    /// The later participant in canonical order.
    #[must_use]
    pub const fn second(&self) -> &ResolvedInput {
        &self.second
    }

    /// The exact node and values that disagree.
    #[must_use]
    pub const fn overlap(&self) -> &Overlap {
        &self.overlap
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("first", self.first.to_canonical_value()),
            member("overlap", self.overlap.to_canonical_value()),
            member("second", self.second.to_canonical_value()),
        ])
    }

    /// The witnessed contradiction one recorded object states, the inverse of
    /// [`Self::to_canonical_value`] and beside it.
    fn decode(member: &str, value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item(member, value, |reader| {
            Ok(Self {
                first: ResolvedInput::decode("first", reader.required_member("first")?)?,
                second: ResolvedInput::decode("second", reader.required_member("second")?)?,
                overlap: Overlap::decode("overlap", reader.required_member("overlap")?)?,
            })
        })
    }
}

impl fmt::Display for WitnessedOverlap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} vs {}: {}", self.first, self.second, self.overlap)
    }
}

/// Every contradiction one input resolution found, in canonical order.
///
/// Deterministic by construction: [`crate::resolve_inputs`] composes inputs in a
/// canonical order derived only from declared and recorded values, and this type
/// preserves that order rather than imposing an observed one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlapWitness {
    overlaps: Vec<WitnessedOverlap>,
}

impl OverlapWitness {
    #[must_use]
    pub const fn new(overlaps: Vec<WitnessedOverlap>) -> Self {
        Self { overlaps }
    }

    #[must_use]
    pub fn overlaps(&self) -> &[WitnessedOverlap] {
        &self.overlaps
    }

    /// The byte-stable canonical encoding of this witness.
    ///
    /// Given the same participating inputs and the same immutable content, this
    /// is byte-identical across replicas and reruns. It carries no record
    /// identity of its own for exactly that reason.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        self.to_canonical_value().to_canonical_bytes()
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::array(
            self.overlaps
                .iter()
                .map(WitnessedOverlap::to_canonical_value),
        )
    }

    /// The witness one recorded array states, the inverse of
    /// [`Self::to_canonical_value`] and beside it.
    fn decode(member: &str, value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        let items = value
            .items()
            .ok_or_else(|| RecordDecodeError::UnexpectedShape {
                member: member.to_owned(),
                expected: "an array",
            })?;
        Ok(Self {
            overlaps: items
                .iter()
                .map(|overlap| WitnessedOverlap::decode(member, overlap))
                .collect::<Result<Vec<_>, _>>()?,
        })
    }
}

impl fmt::Display for OverlapWitness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for overlap in &self.overlaps {
            writeln!(f, "{overlap}")?;
        }
        Ok(())
    }
}

/// The durable fact that one Activation's immutable inputs contradicted.
///
/// This is engine provenance, not semantic input. §8: an `input_conflicted`
/// Activation "has no Waking evidence of its own. Its conflict record is engine
/// provenance/control state, not ambient semantic input." Recovery binds the
/// divergent operands from their original producers rather than consuming
/// anything from here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputConflictFact {
    id: RecordId,
    activation: ActivationId,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
    witness: OverlapWitness,
}

impl InputConflictFact {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::InputConflict;

    #[must_use]
    pub fn new(id: RecordId, activation: ActivationId, witness: OverlapWitness) -> Self {
        Self::new_at(id, activation, witness, current_timestamp())
    }

    /// Creates a conflict observation with an explicit chronology value.
    #[must_use]
    pub const fn new_at(
        id: RecordId,
        activation: ActivationId,
        witness: OverlapWitness,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            activation,
            continuation: None,
            observed_at: Some(observed_at),
            witness,
        }
    }

    /// Assigns this conflict observation to its owning continuation.
    #[must_use]
    pub fn in_continuation(mut self, continuation: ExecutionContinuationId) -> Self {
        self.continuation = Some(continuation);
        self
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The Activation this contradiction terminalizes.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The continuation that owns this conflict observation, when recorded.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }

    /// When this conflict observation was created; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// The deterministic overlap witness.
    #[must_use]
    pub const fn witness(&self) -> &OverlapWitness {
        &self.witness
    }

    /// The terminal disposition this contradiction determines.
    #[must_use]
    pub fn disposition(&self) -> TerminalDisposition {
        let disposition = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            self.activation,
            Disposition::InputConflicted,
        );
        match self.continuation {
            Some(continuation) => disposition.in_continuation(continuation),
            None => disposition,
        }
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
        members.push(member("witness", self.witness.to_canonical_value()));
        body(members)
    }

    /// The whole conflict fact one recorded body states, witness included.
    ///
    /// This is the read direction §4.2 asks for by name: the witness is
    /// preserved "sufficient for `--why` and later analysis", which is only
    /// true of one that can be read back. It is a *rendering* read and nothing
    /// more. §8's rule that recovery "binds the divergent operands from their
    /// original producers rather than consuming anything from here" is what
    /// keeps [`InputConflictFacts`] beside this as the narrow view the
    /// frontier uses: reconstruction never calls this, so no operand it
    /// returns can reach dataflow.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::InputConflict)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                continuation: reader.optional_continuation()?,
                observed_at: optional_timestamp(reader, "observed_at")?,
                witness: OverlapWitness::decode("witness", reader.required_member("witness")?)?,
            })
        })
    }
}

/// What one recorded input-conflict body says about the Activation it
/// terminalized.
///
/// The frontier asks a conflict fact one question — which Activation's
/// immutable inputs contradicted — because that is what makes the paired
/// `input_conflicted` disposition legible as a contradiction decided *before*
/// any Waking rather than as an attempt that failed.
///
/// The deterministic overlap witness beside it is operator evidence, and this
/// is not a whole-record decoder for it. §8 already settles why: the conflict
/// record is "engine provenance/control state, not ambient semantic input", and
/// "recovery binds the divergent operands from their original producers rather
/// than consuming anything from here". Reconstructing the witness into
/// [`ResolvedInput`] and [`Overlap`] values would build exactly the operands
/// that rule says not to consume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputConflictFacts {
    id: RecordId,
    activation: ActivationId,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
}

impl InputConflictFacts {
    /// The conflict facts one recorded body states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record_projection(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::InputConflict)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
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

    /// The Activation whose immutable inputs contradicted.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The continuation that owns this conflict observation, when recorded.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }

    /// When the source conflict was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }
}

/// The semantic fate of one Activation.
///
/// Deliberately minimal: which Activation, which member of the closed
/// disposition vocabulary. Every terminal disposition GIWRI records uses this
/// shape, whether or not a Waking stood behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalDisposition {
    id: RecordId,
    activation: ActivationId,
    disposition: Disposition,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
}

impl TerminalDisposition {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::TerminalDisposition;

    #[must_use]
    pub fn new(id: RecordId, activation: ActivationId, disposition: Disposition) -> Self {
        Self::new_at(id, activation, disposition, current_timestamp())
    }

    /// Creates a terminal disposition with an explicit chronology value.
    #[must_use]
    pub const fn new_at(
        id: RecordId,
        activation: ActivationId,
        disposition: Disposition,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            activation,
            disposition,
            continuation: None,
            observed_at: Some(observed_at),
        }
    }

    /// Assigns this terminal disposition to its owning continuation.
    #[must_use]
    pub fn in_continuation(mut self, continuation: ExecutionContinuationId) -> Self {
        self.continuation = Some(continuation);
        self
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.disposition
    }

    /// The continuation that owns this terminal disposition, when recorded.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }

    /// When this terminal fact was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// Whether a Waking stands behind this disposition, and therefore whether
    /// there is any physical attempt retry could repeat.
    ///
    /// `input_conflicted` is decided while assembling immutable inputs, before
    /// a Waking is authorized, so it is never retryable physical execution.
    /// `skipped` never ran either. Retry applies to attempts, and these have
    /// none. `cancelled` can be either started or not, so a disposition
    /// alone cannot establish a retryable Waking for it.
    #[must_use]
    pub const fn is_waking_backed(&self) -> bool {
        match self.disposition {
            Disposition::ExecutionFailed | Disposition::ContractFailed | Disposition::Abandoned => {
                true
            }
            // `resolved` may or may not have had a Waking — exact substitution
            // resolves an Activation with none — so it is not claimed here.
            Disposition::Resolved
            | Disposition::InputConflicted
            | Disposition::Skipped
            | Disposition::Cancelled
            | Disposition::PublishAmbiguous => false,
        }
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
            "disposition",
            CanonicalJson::string(self.disposition.key()),
        ));
        body(members)
    }

    /// The terminal disposition one recorded body states.
    ///
    /// The body is three exactly-stated members, so this round trip is
    /// lossless — which is what lets restart read an Activation's semantic fate
    /// back without asking any attempt what it thought had happened.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        BodyReader::of_record(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::TerminalDisposition)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                disposition: reader.named("disposition", Disposition::from_key)?,
                continuation: reader.optional_continuation()?,
                observed_at: optional_timestamp(reader, "observed_at")?,
            })
        })
    }
}

/// Error returned when a conflict group would not be one truthful fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictGroupError {
    /// The disposition terminalizes a different Activation than the conflict.
    DivergentActivation {
        /// The Activation the conflict fact names.
        conflict: ActivationId,
        /// The Activation the disposition names.
        disposition: ActivationId,
    },
    /// The disposition is not `input_conflicted`. A conflict fact determines
    /// that disposition and no other.
    WrongDisposition(Disposition),
    /// The conflict and disposition are not assigned to the same continuation.
    MismatchedContinuation {
        /// The continuation assigned to the conflict fact.
        conflict: Option<ExecutionContinuationId>,
        /// The continuation assigned to the disposition.
        disposition: Option<ExecutionContinuationId>,
    },
}

impl fmt::Display for ConflictGroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DivergentActivation {
                conflict,
                disposition,
            } => write!(
                f,
                "the conflict terminalizes {conflict} but the disposition names {disposition}"
            ),
            Self::WrongDisposition(disposition) => write!(
                f,
                "an input conflict determines 'input_conflicted', not '{}'",
                disposition.key()
            ),
            Self::MismatchedContinuation {
                conflict,
                disposition,
            } => write!(
                f,
                "the conflict belongs to continuation {conflict:?} but the disposition belongs to {disposition:?}"
            ),
        }
    }
}

impl std::error::Error for ConflictGroupError {}

/// Records one contradiction and the `input_conflicted` disposition it
/// determines, atomically and without any Waking.
///
/// Both bodies are preserved before either identity is admitted, so the one
/// invalid recovered state — authority naming content the store cannot provide
/// — has no moment at which it could be created. The two admissions then
/// finalize together: after an interruption either both are authoritative or
/// neither is, and CAS residue from an abandoned attempt proves nothing was
/// recorded.
///
/// # Errors
///
/// Returns [`ConflictGroupOutcome::Group`] when the pair would not be one
/// truthful fact — decided before anything is preserved — and
/// [`ConflictGroupOutcome::Resolution`] when the group could not become durable.
pub fn record_input_conflict<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    conflict: &InputConflictFact,
    disposition: &TerminalDisposition,
) -> Result<Finalized, ConflictGroupOutcome>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if disposition.disposition() != Disposition::InputConflicted {
        return Err(ConflictGroupOutcome::Group(
            ConflictGroupError::WrongDisposition(disposition.disposition()),
        ));
    }
    if disposition.activation() != conflict.activation() {
        return Err(ConflictGroupOutcome::Group(
            ConflictGroupError::DivergentActivation {
                conflict: conflict.activation(),
                disposition: disposition.activation(),
            },
        ));
    }
    if disposition.continuation() != conflict.continuation() {
        return Err(ConflictGroupOutcome::Group(
            ConflictGroupError::MismatchedContinuation {
                conflict: conflict.continuation(),
                disposition: disposition.continuation(),
            },
        ));
    }

    record_disposition(
        content,
        registry,
        Some(&Evidence {
            id: conflict.id(),
            domain: InputConflictFact::DOMAIN,
            bytes: conflict.to_canonical_bytes(),
        }),
        disposition,
    )
    .map_err(ConflictGroupOutcome::from)
}

/// Admits one Waking-free terminal disposition without additional evidence.
///
/// This is used for terminal outcomes such as a scheduler skip. The
/// disposition is the complete durable fact; callers must not use it when a
/// separate evidence record determines the outcome.
///
/// # Errors
///
/// Returns a storage failure if the disposition cannot be preserved and
/// admitted atomically.
pub fn record_terminal_disposition<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    disposition: &TerminalDisposition,
) -> Result<Finalized, InputResolutionError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    record_disposition(content, registry, None, disposition)
}

/// The record a terminal disposition is determined by, ready to be made
/// durable: which identity it will be admitted under, which domain its body is
/// digested in, and the canonical body itself.
///
/// Named rather than a triple because the three are only meaningful together
/// and only in that order — an identity of one family carrying another family's
/// body would be durable history that reads as authoritative — and because the
/// two callers compose it out of two different record families, which a
/// positional tuple leaves them free to compose differently.
pub(crate) struct Evidence {
    /// The identity the body is admitted under.
    pub(crate) id: RecordId,
    /// The domain the body is digested in.
    pub(crate) domain: DigestDomain,
    /// The canonical body, exactly as it will be preserved.
    pub(crate) bytes: Vec<u8>,
}

/// The one preserve-then-admit sequence every Waking-free terminal disposition
/// is recorded through, with the evidence body that determines it when one
/// exists.
///
/// Both bodies are preserved before either identity is admitted and the
/// admissions finalize together, so the one invalid recovered state — an
/// authoritative record whose body the store cannot produce — has no moment at
/// which it could be created, and a group is either wholly visible or wholly
/// absent. Two spellings of that sequence would be two chances to get the
/// order wrong for one of the two callers.
pub(crate) fn record_disposition<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    evidence: Option<&Evidence>,
    disposition: &TerminalDisposition,
) -> Result<Finalized, InputResolutionError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved_evidence = match evidence {
        None => None,
        Some(evidence) => Some((
            evidence.id,
            content.preserve(evidence.domain, &evidence.bytes)?,
        )),
    };
    let stated = disposition.to_canonical_bytes();
    let disposition_body = content.preserve(TerminalDisposition::DOMAIN, &stated)?;

    let mut transaction = registry.begin()?;
    if let Some((id, body)) = preserved_evidence {
        transaction.admit(id, body)?;
    }
    transaction.admit(disposition.id(), disposition_body)?;
    Ok(transaction.finalize()?)
}

/// Why recording a conflict group did not succeed: the group would not have
/// been truthful, or the store could not make it durable.
///
/// Both taxonomies survive rather than being flattened, because "these two
/// records do not describe one fact" and "the disk could not answer" call for
/// different responses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictGroupOutcome {
    Group(ConflictGroupError),
    Resolution(InputResolutionError),
}

impl fmt::Display for ConflictGroupOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group(error) => error.fmt(f),
            Self::Resolution(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ConflictGroupOutcome {}

impl From<InputResolutionError> for ConflictGroupOutcome {
    fn from(error: InputResolutionError) -> Self {
        Self::Resolution(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dataflow_fixture as fixture;
    use giwri_store::AssumedDurable;
    use giwri_store::{
        DurabilityObservation, MemoryObjectStore, MemoryRecordRegistry, RecordingDurability,
        RegistryFailPoint, verify,
    };
    use std::sync::Arc;

    /// The witness §4.2 preserves "sufficient for `--why`" is only sufficient
    /// if it reads back, so the whole fact round-trips through the decoder
    /// beside its own encoder — participating sources, source classes, target
    /// paths, access, immutable values, and the overlap itself.
    #[test]
    fn a_contradiction_has_no_coherent_input_set() {
        let (store, _) = fixture::store();
        let held = fixture::file(&store, b"{}");
        let other = fixture::file(&store, b"{\"changed\":true}");
        let workspace = fixture::tree(&store, &[("config.json", held)]);
        let routed = [
            fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
            fixture::routed("config", "/app/config.json", fixture::file_value(other)),
        ];
        assert_eq!(
            fixture::reading_at(
                &store,
                giwri_domain::ActivationId::generate(),
                &routed,
                None
            ),
            None
        );
    }

    #[test]
    fn a_recorded_conflict_fact_reads_back_whole_witness_and_all() {
        let (store, _) = fixture::store();
        let fact = fixture::simple_conflict(&store);

        let read = InputConflictFact::decode(&fact.to_canonical_bytes())
            .expect("what the encoder beside it wrote");
        let projected = InputConflictFacts::decode(&fact.to_canonical_bytes())
            .expect("the recovery projection reads chronology too");
        assert_eq!(read, fact);
        assert_eq!(projected.observed_at(), fact.observed_at());
        assert_eq!(read.continuation(), None, "legacy facts remain readable");
        assert_eq!(read.witness().overlaps().len(), 1);
        assert_eq!(
            read.witness().to_canonical_bytes(),
            fact.witness().to_canonical_bytes()
        );

        let continuation = ExecutionContinuationId::generate();
        let owned = fact.clone().in_continuation(continuation);
        let owned_bytes = owned.to_canonical_bytes();
        let owned_read = InputConflictFact::decode(&owned_bytes).expect("ownership reads back");
        assert_eq!(owned_read, owned);
        assert_eq!(owned_read.continuation(), Some(continuation));
        assert_eq!(
            InputConflictFacts::decode(&owned_bytes)
                .expect("the narrow ownership projection reads back")
                .continuation(),
            Some(continuation)
        );

        let foreign_owner = RecordId::generate(RecordKind::Activation).to_string();
        let malformed_owner = String::from_utf8(owned_bytes)
            .expect("canonical JSON is UTF-8")
            .replace(&continuation.to_string(), &foreign_owner);
        assert_eq!(
            InputConflictFact::decode(malformed_owner.as_bytes())
                .expect_err("a malformed typed owner is refused"),
            RecordDecodeError::UnreadableValue {
                member: "continuation".to_owned(),
                value: foreign_owner,
            }
        );
    }

    /// The witness is an array of contradicting pairs, and a body that states
    /// something else there is refused rather than read as an empty one —
    /// "no contradictions" and "a witness this build cannot read" are not the
    /// same fact.
    #[test]
    fn a_witness_that_is_not_an_array_of_pairs_is_refused() {
        assert_eq!(
            OverlapWitness::decode("witness", &CanonicalJson::null()).unwrap_err(),
            RecordDecodeError::UnexpectedShape {
                member: "witness".to_owned(),
                expected: "an array",
            }
        );
    }

    /// Invariant 3's determinism clause: the same operands produce byte-equal
    /// witnesses on independent runs, even though each run mints fresh record
    /// identities for the fact that carries it.
    #[test]
    fn a_witness_is_byte_identical_across_independent_runs() {
        let (store, _) = fixture::store();
        let held = fixture::file(&store, b"{}");
        let other = fixture::file(&store, b"{\"changed\":true}");
        let workspace = fixture::tree(&store, &[("config.json", held)]);
        // Provenance is part of the operands, so it is fixed across both runs
        // exactly as a real pair of recorded predecessors would be.
        let broad = fixture::provenance();
        let narrow = fixture::provenance();

        let witness_of = |order: [usize; 2]| {
            let routed = [
                fixture::routed_from(broad, "workspace", "/app", fixture::tree_value(workspace)),
                fixture::routed_from(
                    narrow,
                    "config",
                    "/app/config.json",
                    fixture::file_value(other),
                ),
            ];
            // A different presentation order must not change the witness.
            let reordered = [routed[order[0]].clone(), routed[order[1]].clone()];
            fixture::conflicted(&store, &reordered)
                .expect("the narrow value is not what the tree holds")
        };

        let first = witness_of([0, 1]);
        let second = witness_of([1, 0]);

        assert_ne!(first.id(), second.id(), "each fact is its own observation");
        assert_eq!(
            first.witness().to_canonical_bytes(),
            second.witness().to_canonical_bytes(),
            "the witness is a function of the operands alone"
        );
        assert_eq!(first.witness(), second.witness());

        // A genuinely different operand changes it: same shape, third value.
        let third = fixture::file(&store, b"{\"third\":true}");
        let different = fixture::conflicted(
            &store,
            &[
                fixture::routed_from(broad, "workspace", "/app", fixture::tree_value(workspace)),
                fixture::routed_from(
                    narrow,
                    "config",
                    "/app/config.json",
                    fixture::file_value(third),
                ),
            ],
        )
        .expect("a third value the tree also does not hold");
        assert_ne!(
            different.witness().to_canonical_bytes(),
            first.witness().to_canonical_bytes(),
            "the witness distinguishes the values that actually disagreed"
        );
    }

    #[test]
    fn a_witness_carries_every_field_the_freeze_requires() {
        let (store, _) = fixture::store();
        let held = fixture::file(&store, b"{}");
        let other = fixture::file(&store, b"{\"changed\":true}");
        let workspace = fixture::tree(&store, &[("config.json", held)]);

        let fact = fixture::conflicted(
            &store,
            &[
                fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
                fixture::routed("config", "/app/config.json", fixture::file_value(other)),
            ],
        )
        .expect("the narrow value is not what the tree holds");
        let encoded = String::from_utf8(fact.witness().to_canonical_bytes()).expect("UTF-8");

        // Participating sources and their source classes.
        assert!(encoded.contains(r#""slot":"workspace""#), "{encoded}");
        assert!(encoded.contains(r#""source":"resolution""#));
        assert!(encoded.contains("activation_resolution:"));
        // Target paths and access semantics.
        assert!(encoded.contains(r#""target":"/app""#));
        assert!(encoded.contains(r#""target":"/app/config.json""#));
        assert!(encoded.contains(r#""access":"read""#));
        // The exact contradicting immutable values: node, kind, digests.
        assert!(encoded.contains(r#""node":"/app/config.json""#));
        assert!(encoded.contains(r#""kind":"directory""#));
        assert!(encoded.contains(r#""kind":"file""#));
        assert!(encoded.contains(&held.to_string()));
        assert!(encoded.contains(&other.to_string()));
        assert!(encoded.contains(r#""relation":"contains""#));
        assert!(encoded.contains(r#""disagreement":"content""#));

        // An absence witness spells absence as no member, never as a value.
        let absent = fixture::conflicted(
            &store,
            &[
                fixture::routed("workspace", "/app", fixture::tree_value(workspace)),
                fixture::routed("missing", "/app/absent", fixture::file_value(other)),
            ],
        )
        .expect("the tree has no such path");
        let absent_bytes = String::from_utf8(absent.witness().to_canonical_bytes()).expect("UTF-8");
        assert!(absent_bytes.contains(r#""disagreement":"absent""#));
        assert!(!absent_bytes.contains(r#""held""#), "{absent_bytes}");

        assert!(fact.witness().to_string().contains("vs"));
        assert!(format!("{fact:?}").contains("InputConflictFact"));
        assert!(
            fact.witness().overlaps()[0]
                .to_string()
                .contains("/app/config.json")
        );
    }

    /// Invariant 8 and §20.9: the pair is all-or-nothing, no Waking exists, and
    /// nothing about the Activation is retryable physical execution.
    #[test]
    fn a_conflict_and_its_disposition_finalize_together_or_not_at_all() {
        let (store, _) = fixture::store();
        let fact = fixture::simple_conflict(&store);
        let disposition = fact.disposition();

        // Abandoned at the finalization barrier: neither record survives.
        let observer = Arc::new(RecordingDurability::aborting_at_registry(
            RegistryFailPoint::BeforeFinalizationBarrier,
        ));
        let interrupted =
            MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer.clone()));
        let refused = record_input_conflict(&store, &interrupted, &fact, &disposition)
            .expect_err("the observer stops the group at its barrier");
        assert!(matches!(refused, ConflictGroupOutcome::Resolution(_)));
        assert_ne!(refused.to_string(), "");
        assert!(
            observer
                .registry_reached()
                .contains(&RegistryFailPoint::BeforeFinalizationBarrier)
        );

        // Reopening exposes neither identity.
        assert!(interrupted.is_empty(), "an abandoned group leaves nothing");
        assert!(
            interrupted.lookup(fact.id()).expect("reads").is_none(),
            "the conflict fact is not authoritative"
        );
        assert!(
            interrupted
                .lookup(disposition.id())
                .expect("reads")
                .is_none(),
            "and neither is the disposition"
        );

        // Retried without the interruption, both arrive together.
        let registry = MemoryRecordRegistry::new();
        let finalized = record_input_conflict(&store, &registry, &fact, &disposition)
            .expect("the group finalizes");
        assert_eq!(finalized.len(), 2, "one transaction, two admissions");
        assert!(registry.lookup(fact.id()).expect("reads").is_some());
        assert!(registry.lookup(disposition.id()).expect("reads").is_some());
        assert!(verify(&store, &registry).is_clean());

        // No Waking exists, and none is expected.
        for absent in [RecordKind::Waking, RecordKind::WakingResult] {
            assert!(
                registry.enumerate(Some(absent)).expect("reads").is_empty(),
                "a pre-Waking conflict records no {absent}"
            );
        }
        assert!(
            registry
                .enumerate(Some(RecordKind::ActivationResolution))
                .expect("reads")
                .is_empty(),
            "and no ActivationResolution either"
        );
        assert!(
            !disposition.is_waking_backed(),
            "input_conflicted is never retryable physical execution"
        );

        // Re-recording the same group converges rather than duplicating.
        record_input_conflict(&store, &registry, &fact, &disposition)
            .expect("the same identities and the same bodies converge");
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn a_group_that_would_not_be_one_truthful_fact_is_refused_before_anything_is_preserved() {
        let store = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let (values, _) = fixture::store();
        let fact = fixture::simple_conflict(&values);

        // A disposition that is not `input_conflicted`.
        let wrong = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            fact.activation(),
            Disposition::ContractFailed,
        );
        let refused = record_input_conflict(&store, &registry, &fact, &wrong)
            .expect_err("a conflict determines input_conflicted");
        assert_eq!(
            refused,
            ConflictGroupOutcome::Group(ConflictGroupError::WrongDisposition(
                Disposition::ContractFailed
            ))
        );
        assert!(refused.to_string().contains("not 'contract_failed'"));

        // A disposition terminalizing another Activation.
        let other = ActivationId::generate();
        let divergent = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            other,
            Disposition::InputConflicted,
        );
        let refused = record_input_conflict(&store, &registry, &fact, &divergent)
            .expect_err("the pair must name one Activation");
        assert_eq!(
            refused,
            ConflictGroupOutcome::Group(ConflictGroupError::DivergentActivation {
                conflict: fact.activation(),
                disposition: other,
            })
        );
        assert!(refused.to_string().contains("terminalizes"));

        let continuation = ExecutionContinuationId::generate();
        let owned_fact = fact.clone().in_continuation(continuation);
        for mismatched in [
            TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                fact.activation(),
                Disposition::InputConflicted,
            ),
            TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                fact.activation(),
                Disposition::InputConflicted,
            )
            .in_continuation(ExecutionContinuationId::generate()),
        ] {
            let refused = record_input_conflict(&store, &registry, &owned_fact, &mismatched)
                .expect_err("ownership must agree across the atomic group");
            assert!(matches!(
                refused,
                ConflictGroupOutcome::Group(ConflictGroupError::MismatchedContinuation { .. })
            ));
            assert!(
                refused
                    .to_string()
                    .contains("the conflict belongs to continuation"),
                "the refusal locates the mismatched continuation owners"
            );
        }
        assert!(
            registry.is_empty(),
            "mismatched ownership is rejected pre-write"
        );

        assert!(registry.is_empty(), "nothing was admitted");
        assert!(
            !store
                .contains(&giwri_domain::ContentDigest::compute(
                    InputConflictFact::DOMAIN,
                    &fact.to_canonical_bytes(),
                ))
                .expect("reads"),
            "and the conflict body was never preserved either"
        );

        let as_error: &dyn std::error::Error = &refused;
        assert_ne!(as_error.to_string(), "");
        assert!(format!("{refused:?}").contains("DivergentActivation"));
    }

    #[test]
    fn a_terminal_disposition_states_one_activations_fate_and_nothing_else() {
        let activation = ActivationId::generate();
        let record = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation,
            Disposition::InputConflicted,
        );
        let encoded = String::from_utf8(record.to_canonical_bytes()).expect("UTF-8");
        let observed_at = record.observed_at().expect("new facts have a timestamp");
        assert_eq!(observed_at.clock(), giwri_domain::ClockQuality::Unknown);

        assert_eq!(
            encoded,
            format!(
                concat!(
                    r#"{{"activation":"{activation}","disposition":"input_conflicted","#,
                    r#""id":"{id}","observed_at":{{"clock":"unknown","utc_ms":{utc_ms}}},"schema":1}}"#
                ),
                activation = activation,
                id = record.id(),
                utc_ms = observed_at.utc_ms(),
            )
        );
        let legacy_member = format!(
            r#","observed_at":{{"clock":"unknown","utc_ms":{}}}"#,
            observed_at.utc_ms()
        );
        let legacy = encoded.replace(&legacy_member, "");
        let decoded = TerminalDisposition::decode(legacy.as_bytes())
            .expect("legacy fact without chronology remains readable");
        assert_eq!(decoded.observed_at(), None);
        assert_eq!(decoded.to_canonical_bytes(), legacy.as_bytes());
        let malformed = encoded.replace("\"clock\":\"unknown\"", "\"clock\":\"untrusted\"");
        assert!(TerminalDisposition::decode(malformed.as_bytes()).is_err());
        assert_eq!(record.activation(), activation);
        assert_eq!(record.disposition(), Disposition::InputConflicted);
        assert_eq!(
            TerminalDisposition::DOMAIN,
            DigestDomain::TerminalDisposition
        );
        assert!(format!("{record:?}").contains("TerminalDisposition"));

        // The shape S13 reuses: the same record with another disposition.
        for (disposition, waking_backed) in [
            (Disposition::Resolved, false),
            (Disposition::ExecutionFailed, true),
            (Disposition::ContractFailed, true),
            (Disposition::InputConflicted, false),
            (Disposition::Abandoned, true),
            (Disposition::Skipped, false),
            (Disposition::PublishAmbiguous, false),
            (Disposition::Cancelled, false),
        ] {
            let other = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                activation,
                disposition,
            );
            assert_eq!(
                other.is_waking_backed(),
                waking_backed,
                "for {disposition:?}"
            );
            assert!(
                String::from_utf8(other.to_canonical_bytes())
                    .expect("UTF-8")
                    .contains(disposition.key())
            );
        }
        assert_eq!(Disposition::ALL.len(), 8);
    }

    #[test]
    fn a_conflict_fact_body_is_pinned_to_exactly_these_bytes() {
        let (store, _) = fixture::store();
        let fact = fixture::simple_conflict(&store);
        let encoded = String::from_utf8(fact.to_canonical_bytes()).expect("UTF-8");
        let witness = String::from_utf8(fact.witness().to_canonical_bytes()).expect("UTF-8");
        let observed_at = fact.observed_at().expect("new facts have a timestamp");
        assert_eq!(observed_at.clock(), giwri_domain::ClockQuality::Unknown);

        assert_eq!(
            encoded,
            format!(
                r#"{{"activation":"{activation}","id":"{id}","observed_at":{{"clock":"unknown","utc_ms":{utc_ms}}},"schema":1,"witness":{witness}}}"#,
                activation = fact.activation(),
                id = fact.id(),
                utc_ms = observed_at.utc_ms(),
                witness = witness,
            )
        );
        let legacy_member = format!(
            r#","observed_at":{{"clock":"unknown","utc_ms":{}}}"#,
            observed_at.utc_ms()
        );
        let legacy = encoded.replace(&legacy_member, "");
        let decoded = InputConflictFact::decode(legacy.as_bytes())
            .expect("legacy fact without chronology remains readable");
        assert_eq!(decoded.observed_at(), None);
        assert_eq!(decoded.to_canonical_bytes(), legacy.as_bytes());
        assert_eq!(fact.id().kind(), RecordKind::InputConflict);
        assert_eq!(InputConflictFact::DOMAIN, DigestDomain::InputConflict);

        // The disposition it determines names the same Activation.
        let disposition = fact.disposition();
        assert_eq!(disposition.activation(), fact.activation());
        assert_eq!(disposition.disposition(), Disposition::InputConflicted);
        assert_eq!(disposition.id().kind(), RecordKind::TerminalDisposition);
        assert_ne!(
            fact.disposition().id(),
            disposition.id(),
            "each is its own observation"
        );
    }

    /// A disagreement keyword this build does not record is refused naming
    /// the member, through the same reader every recorded witness arrives by.
    #[test]
    fn an_unrecorded_disagreement_keyword_is_refused_by_name() {
        let (store, _) = fixture::store();
        let fact = fixture::simple_conflict(&store);
        let spelled = String::from_utf8(fact.to_canonical_bytes()).expect("canonical text");
        let start = spelled
            .find("\"disagreement\":\"")
            .expect("the member is spelled")
            + 16;
        let end = start + spelled[start..].find('"').expect("the value closes");
        let corrupted = format!("{}unrecorded{}", &spelled[..start], &spelled[end..]);
        let refused = InputConflictFact::decode(corrupted.as_bytes()).expect_err("refused");
        assert!(
            matches!(&refused, RecordDecodeError::UnreadableValue { member, .. } if member == "disagreement"),
            "{refused:?}"
        );
    }

    /// A strict full decoder refuses a member this build does not read, and a
    /// projection still refuses a layout schema it does not implement — the
    /// two refusals of the closed-body law, each named.
    #[test]
    fn the_closed_body_refusals_name_the_member_and_the_schema() {
        let disposition = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            ActivationId::generate(),
            Disposition::ExecutionFailed,
        );
        let spelled = String::from_utf8(disposition.to_canonical_bytes()).expect("canonical text");

        let padded = spelled.replace(",\"id\":", ",\"extra\":true,\"id\":");
        let refused = TerminalDisposition::decode(padded.as_bytes())
            .expect_err("an unread member is refused, not discarded");
        assert!(
            matches!(&refused, RecordDecodeError::UnclaimedMember(member) if member == "extra"),
            "{refused:?}"
        );

        let advanced = spelled.replace("\"schema\":1", "\"schema\":9");
        let refused = crate::exec_records::WakingResultFacts::decode(advanced.as_bytes())
            .expect_err("a projection still refuses a layout it does not implement");
        assert!(
            matches!(refused, RecordDecodeError::UnsupportedSchema(9)),
            "{refused:?}"
        );
    }

    /// The two records that decide an `input_conflicted` Activation read back
    /// as themselves, which is what lets resume see a terminal Activation
    /// without asking any attempt about it.
    #[test]
    fn the_conflict_group_reads_back_the_activation_it_terminalized() {
        let (store, _) = fixture::store();
        let fact = fixture::simple_conflict(&store);
        let disposition = fact.disposition();

        let facts = InputConflictFacts::decode(&fact.to_canonical_bytes())
            .expect("the conflict facts read back");
        assert_eq!(facts.id(), fact.id());
        assert_eq!(facts.activation(), fact.activation());
        assert_eq!(facts.clone(), facts);
        assert!(format!("{facts:?}").contains("InputConflictFacts"));

        let bytes = disposition.to_canonical_bytes();
        let decoded = TerminalDisposition::decode(&bytes).expect("a disposition reads back");
        assert_eq!(decoded, disposition, "every member survives the round trip");
        assert_eq!(
            decoded.to_canonical_bytes(),
            bytes,
            "and re-encoding is byte-identical, so identity is preserved"
        );
        assert_eq!(
            decoded.disposition(),
            Disposition::InputConflicted,
            "which is the one disposition that had no Waking behind it"
        );
        assert!(!decoded.is_waking_backed());

        let continuation = ExecutionContinuationId::generate();
        let owned_fact = fact.clone().in_continuation(continuation);
        let owned_disposition = owned_fact.disposition();
        assert_eq!(owned_disposition.continuation(), Some(continuation));
        let owned_facts = InputConflictFacts::decode(&owned_fact.to_canonical_bytes())
            .expect("the owner survives the frontier projection");
        assert_eq!(owned_facts.continuation(), Some(continuation));
        let owned_decoded = TerminalDisposition::decode(&owned_disposition.to_canonical_bytes())
            .expect("the paired disposition reads back");
        assert_eq!(owned_decoded, owned_disposition);
        assert_eq!(owned_decoded.continuation(), Some(continuation));

        let registry = MemoryRecordRegistry::new();
        record_input_conflict(&store, &registry, &owned_fact, &owned_disposition)
            .expect("the matching continuation ownership records atomically");
        assert!(
            registry
                .lookup(owned_fact.id())
                .expect("the fact reads")
                .is_some()
        );
        assert!(
            registry
                .lookup(owned_disposition.id())
                .expect("the disposition reads")
                .is_some()
        );
    }

    /// Every terminal disposition is this one record with another member of the
    /// closed vocabulary in it, and every one of them reads back.
    #[test]
    fn every_terminal_disposition_reads_back_as_the_fate_it_recorded() {
        for disposition in Disposition::ALL {
            let recorded = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                ActivationId::generate(),
                disposition,
            );
            assert_eq!(
                TerminalDisposition::decode(&recorded.to_canonical_bytes()),
                Ok(recorded),
            );
        }
        let continuation = ExecutionContinuationId::generate();
        let owned = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            ActivationId::generate(),
            Disposition::Skipped,
        )
        .in_continuation(continuation);
        let owned_read = TerminalDisposition::decode(&owned.to_canonical_bytes())
            .expect("an owned disposition reads back");
        assert_eq!(owned_read, owned);
        assert_eq!(owned_read.continuation(), Some(continuation));
        let unknown = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            ActivationId::generate(),
            Disposition::Skipped,
        );
        let tampered = String::from_utf8(unknown.to_canonical_bytes())
            .expect("canonical bytes are UTF-8")
            .replace(r#""disposition":"skipped""#, r#""disposition":"invented""#);
        assert_eq!(
            TerminalDisposition::decode(tampered.as_bytes()).expect_err("refused"),
            RecordDecodeError::UnreadableValue {
                member: "disposition".to_owned(),
                value: "invented".to_owned(),
            },
        );
        assert_eq!(
            InputConflictFacts::decode(b"[]").expect_err("refused"),
            RecordDecodeError::NotARecordBody,
        );
    }
}
