use crate::capture::CaptureRecord;
use crate::input_conflict::TerminalDisposition;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, activation_observation_members, body, current_timestamp, member,
    optional_timestamp, parsed, record_identity,
};
use crate::slot_observation::{SlotCandidate, SlotObservation};
use giwri_domain::{
    ActivationId, CanonicalJson, ContentDigest, DigestDomain, ExecutionContinuationId,
    ObservationTimestamp, RecordId, RecordKind, WakingId,
};
use giwri_grammar::{Disposition, Name};
use std::fmt;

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
    pub fn id(&self) -> RecordId {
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
    pub fn id(&self) -> RecordId {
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
    /// A boundary Capture's own record is its resolved fate; the Activation
    /// association is carried by the scheduler's settled-activation context.
    Capture {
        activation: ActivationId,
        record: Box<CaptureRecord>,
    },
}

impl ActivationFate {
    /// The Activation this fate settles.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        match self {
            Self::Resolved(resolution) => resolution.activation,
            Self::Terminal(disposition) => disposition.activation(),
            Self::Capture { activation, .. } => *activation,
        }
    }

    /// The disposition this fate is.
    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        match self {
            Self::Resolved(_) | Self::Capture { .. } => Disposition::Resolved,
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
            Self::Terminal(_) | Self::Capture { .. } => None,
        }
    }

    /// The durable identity of the record carrying this fate.
    #[must_use]
    pub fn id(&self) -> RecordId {
        match self {
            Self::Resolved(resolution) => resolution.id,
            Self::Terminal(disposition) => disposition.id(),
            Self::Capture { record, .. } => record.id(),
        }
    }

    /// The identity domain this fate's canonical body is digested in.
    #[must_use]
    pub fn domain(&self) -> DigestDomain {
        match self {
            Self::Resolved(_) => ActivationResolution::DOMAIN,
            Self::Terminal(_) => TerminalDisposition::DOMAIN,
            Self::Capture { .. } => CaptureRecord::DOMAIN,
        }
    }

    /// The canonical RFC 8785 bytes of the record body carrying this fate.
    ///
    /// # Panics
    ///
    /// A `CaptureRecord` whose authority envelope cannot be canonically encoded
    /// is not a valid admitted fate; this variant only wraps an admitted record.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        match self {
            Self::Resolved(resolution) => resolution.to_canonical_bytes(),
            Self::Terminal(disposition) => disposition.to_canonical_bytes(),
            Self::Capture { record, .. } => record
                .to_canonical_bytes()
                .expect("an admitted CaptureRecord has a canonical authority envelope"),
        }
    }
}
