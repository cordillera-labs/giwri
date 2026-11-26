use crate::capture::CaptureRecord;
use crate::exec_records::WakingResultRoutingFacts;
use crate::input_conflict::TerminalDisposition;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, activation_observation_members, body_with_schema,
    current_timestamp, member, optional_timestamp, parsed, record_identity,
};
use crate::slot_observation::{SlotCandidate, SlotObservation};
use crate::terminal::RecordedAttempt;
use giwri_domain::{
    ActivationId, CanonicalJson, ContentDigest, DigestDomain, ExecutionContinuationId,
    ObservationTimestamp, RecordId, RecordKind, WakingId,
};
use giwri_grammar::{Disposition, Name};
use giwri_store::{ContentStore, PhysicalObjectStore, RecordRegistry};
use std::collections::BTreeSet;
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationResolutionFacts {
    id: RecordId,
    activation: ActivationId,
    basis: Basis,
    outcome: Option<Name>,
    outcome_selection: Option<OutcomeSelectionEvidence>,
    outcomes: Option<BTreeSet<Name>>,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
}

impl ActivationResolutionFacts {
    /// The resolution facts one recorded `ActivationResolution` body states.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        let schema = resolution_schema(&body)?;
        BodyReader::of_record_projection_schema(&body, schema, |reader| {
            let (outcome, outcome_selection) = resolution_outcome(reader, schema)?;
            let outcomes = resolution_outcome_set(reader, schema)?;
            Ok(Self {
                id: record_identity(reader, RecordKind::ActivationResolution)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                basis: reader.named("basis", Basis::of_recorded)?,
                outcome,
                outcome_selection,
                outcomes,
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

    /// The declared gate outcome selected by this resolution, absent for
    /// legacy records and resolutions that have no named outcome.
    #[must_use]
    pub fn outcome(&self) -> Option<&Name> {
        self.outcome.as_ref()
    }

    /// How the selected outcome was chosen, when schema 3 recorded it.
    #[must_use]
    pub const fn outcome_selection(&self) -> Option<OutcomeSelectionEvidence> {
        self.outcome_selection
    }

    /// The canonical authored outcome set of a schema-4 classifier
    /// resolution, possibly empty; absent for every earlier layout and for a
    /// resolution of a Summon that declares no outcomes.
    #[must_use]
    pub const fn outcomes(&self) -> Option<&BTreeSet<Name>> {
        self.outcomes.as_ref()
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

/// Why an exit-selected resolution could not be tied to its admitted attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitSelectionVerificationError {
    /// The resolution is not based on a physical attempt.
    NotAttemptBased,
    /// The resolution lacks schema-3 exit-selection evidence.
    NotExitSelected,
    /// No admitted `WakingResult` records the source Waking.
    MissingWakingResult { waking: WakingId },
    /// More than one admitted `WakingResult` records the source Waking.
    MultipleWakingResults { waking: WakingId },
    /// The admitted attempt belongs to another Activation.
    ActivationMismatch {
        resolution: ActivationId,
        result: ActivationId,
    },
    /// The physical attempt was a signal, timeout, or pre-launch failure.
    PhysicalAttemptNotExit {
        result: RecordId,
        attempt: RecordedAttempt,
    },
    /// The `WakingResult` records a failed classification rather than a resolved gate.
    SourceNotResolved { result: RecordId },
    /// The recorded physical exit code differs from the selection evidence.
    ExitCodeMismatch { expected: i32, actual: i32 },
    /// An admitted `WakingResult` could not be read and validated.
    UnreadableResult { result: RecordId, detail: String },
    /// The registry or content store could not answer.
    Storage(String),
}

impl fmt::Display for ExitSelectionVerificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAttemptBased => {
                f.write_str("an exit-selected ActivationResolution must be based on a Waking")
            }
            Self::NotExitSelected => f.write_str(
                "the ActivationResolution does not carry schema-3 exit-selection evidence",
            ),
            Self::MissingWakingResult { waking } => {
                write!(f, "no admitted WakingResult records source Waking {waking}")
            }
            Self::MultipleWakingResults { waking } => write!(
                f,
                "more than one admitted WakingResult records source Waking {waking}"
            ),
            Self::ActivationMismatch { resolution, result } => write!(
                f,
                "the resolution names Activation {resolution}, but its WakingResult names {result}"
            ),
            Self::PhysicalAttemptNotExit { result, attempt } => write!(
                f,
                "WakingResult {result} records {attempt:?}, not a physical exit"
            ),
            Self::SourceNotResolved { result } => write!(
                f,
                "WakingResult {result} does not record a resolved exit-selected outcome"
            ),
            Self::ExitCodeMismatch { expected, actual } => write!(
                f,
                "the resolution records exit code {expected}, but its WakingResult records {actual}"
            ),
            Self::UnreadableResult { result, detail } => {
                write!(f, "admitted WakingResult {result} is unreadable: {detail}")
            }
            Self::Storage(detail) => f.write_str(detail),
        }
    }
}

impl std::error::Error for ExitSelectionVerificationError {}

/// Verifies schema-3 exit evidence against the unique admitted result for its
/// source Waking. This is a staging primitive: callers must not infer exact-
/// reuse eligibility from it until all lookup and recovery paths invoke it.
///
/// This implementation enumerates and validates every admitted `WakingResult`
/// in the supplied registry to find the source Waking. Its cost is O(registry
/// size), and a malformed unrelated result can make it refuse globally. Before
/// using it in lookup or recovery, preserve selected-lineage isolation and
/// replace this scan with an appropriately verified snapshot or index.
///
/// # Errors
///
/// Refuses missing or ambiguous result admissions, a Waking or Activation
/// mismatch, a physical attempt that did not exit successfully through a
/// resolved classification, or a differing recorded exit code.
pub fn verify_exit_selection_against_admitted_waking_result<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    resolution: &ActivationResolutionFacts,
) -> Result<(), ExitSelectionVerificationError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let Some(waking) = resolution.basis().waking() else {
        return Err(ExitSelectionVerificationError::NotAttemptBased);
    };
    let Some(OutcomeSelectionEvidence::Exit { exit_code }) = resolution.outcome_selection() else {
        return Err(ExitSelectionVerificationError::NotExitSelected);
    };

    let admissions = registry
        .enumerate(Some(RecordKind::WakingResult))
        .map_err(|error| ExitSelectionVerificationError::Storage(error.to_string()))?;
    let mut matching = None;
    for admission in admissions {
        let bytes = content
            .load(&admission.digest())
            .map_err(|error| ExitSelectionVerificationError::Storage(error.to_string()))?;
        let result = WakingResultRoutingFacts::decode(&bytes).map_err(|error| {
            ExitSelectionVerificationError::UnreadableResult {
                result: admission.id(),
                detail: error.to_string(),
            }
        })?;
        if result.id() != admission.id() {
            return Err(ExitSelectionVerificationError::UnreadableResult {
                result: admission.id(),
                detail: format!("the body states identity {}", result.id()),
            });
        }
        if result.waking() == waking {
            if matching.is_some() {
                return Err(ExitSelectionVerificationError::MultipleWakingResults { waking });
            }
            matching = Some(result);
        }
    }
    let result = matching.ok_or(ExitSelectionVerificationError::MissingWakingResult { waking })?;
    if result.activation() != resolution.activation() {
        return Err(ExitSelectionVerificationError::ActivationMismatch {
            resolution: resolution.activation(),
            result: result.activation(),
        });
    }
    let actual = match result.attempt() {
        RecordedAttempt::Exited(actual) => actual,
        attempt => {
            return Err(ExitSelectionVerificationError::PhysicalAttemptNotExit {
                result: result.id(),
                attempt,
            });
        }
    };
    if result.classification().disposition() != Disposition::Resolved {
        return Err(ExitSelectionVerificationError::SourceNotResolved {
            result: result.id(),
        });
    }
    if actual != exit_code {
        return Err(ExitSelectionVerificationError::ExitCodeMismatch {
            expected: exit_code,
            actual,
        });
    }
    Ok(())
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

/// Selection evidence attached to an outcome-bearing `ActivationResolution`.
///
/// The exit variant retains the exact physical exit code, rather than only
/// the outcome name shared by all codes in a selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutcomeSelectionEvidence {
    /// The gate selected its outcome by comparing a produced value.
    Value,
    /// The gate selected its outcome from this physical process exit code.
    Exit { exit_code: i32 },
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
    outcome: Option<Name>,
    outcome_selection: Option<OutcomeSelectionEvidence>,
    outcomes: Option<BTreeSet<Name>>,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
    slots: Vec<SlotCandidate>,
}

impl ActivationResolution {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::ActivationResolution;
    /// The legacy resolution layout, which has no selected outcome member.
    pub const SCHEMA: i32 = 1;
    /// The resolution layout that records a selected gate outcome.
    pub const SCHEMA_WITH_OUTCOME: i32 = 2;
    /// The resolution layout that records outcome selection evidence.
    pub const SCHEMA_WITH_SELECTION_EVIDENCE: i32 = 3;
    /// The 0.6 classifier layout: a canonical, possibly empty, authored
    /// outcome *set* and the exit selection evidence that classified it.
    pub const SCHEMA_WITH_OUTCOME_SET: i32 = 4;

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
            outcome: None,
            outcome_selection: None,
            outcomes: None,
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

    /// Records the selected declared outcome on this resolution.
    #[must_use]
    pub fn with_outcome(mut self, outcome: Name) -> Self {
        self.outcome = Some(outcome);
        self.outcomes = None;
        self.outcome_selection = None;
        self
    }

    /// Records a value-selected outcome with its selector kind.
    #[must_use]
    pub fn with_value_outcome(mut self, outcome: Name) -> Self {
        self.outcome = Some(outcome);
        self.outcomes = None;
        self.outcome_selection = Some(OutcomeSelectionEvidence::Value);
        self
    }

    /// Records an exit-selected outcome and the physical exit code that chose it.
    #[must_use]
    pub fn with_exit_outcome(mut self, outcome: Name, exit_code: i32) -> Self {
        self.outcome = Some(outcome);
        self.outcomes = None;
        self.outcome_selection = Some(OutcomeSelectionEvidence::Exit { exit_code });
        self
    }

    /// Records the complete set of authored labels an exit classified, and
    /// the physical exit code that classified it (schema 4). An empty set is
    /// a successful classification with no label, never a failure.
    #[must_use]
    pub fn with_exit_outcome_set(mut self, outcomes: BTreeSet<Name>, exit_code: i32) -> Self {
        self.outcome = None;
        self.outcomes = Some(outcomes);
        self.outcome_selection = Some(OutcomeSelectionEvidence::Exit { exit_code });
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

    /// The declared gate outcome selected by this resolution, when present.
    #[must_use]
    pub fn outcome(&self) -> Option<&Name> {
        self.outcome.as_ref()
    }

    /// How the selected outcome was chosen, when recorded.
    #[must_use]
    pub const fn outcome_selection(&self) -> Option<OutcomeSelectionEvidence> {
        self.outcome_selection
    }

    /// The schema-4 authored outcome set, when this resolution classified one.
    #[must_use]
    pub const fn outcomes(&self) -> Option<&BTreeSet<Name>> {
        self.outcomes.as_ref()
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
        let schema = resolution_schema(&parsed_body)?;
        BodyReader::of_record_schema(&parsed_body, schema, |reader| {
            let id = record_identity(reader, RecordKind::ActivationResolution)?;
            reader.named("activation", |text| text.parse::<ActivationId>().ok())?;
            reader.named("basis", Basis::of_recorded)?;
            resolution_outcome(reader, schema)?;
            resolution_outcome_set(reader, schema)?;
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
        if let Some(outcome) = &self.outcome {
            members.push(member("outcome", CanonicalJson::string(outcome.as_str())));
        }
        if let Some(outcomes) = &self.outcomes {
            members.push(member(
                "outcomes",
                CanonicalJson::array(
                    outcomes
                        .iter()
                        .map(|label| CanonicalJson::string(label.as_str())),
                ),
            ));
        }
        if let Some(selection) = self.outcome_selection {
            members.push(member(
                "outcome_selection",
                match selection {
                    OutcomeSelectionEvidence::Value => CanonicalJson::object_of_distinct_members(
                        vec![member("kind", CanonicalJson::string("value"))],
                    ),
                    OutcomeSelectionEvidence::Exit { exit_code } => {
                        CanonicalJson::object_of_distinct_members(vec![
                            member(
                                "exit_code",
                                CanonicalJson::saturating_integer(i128::from(exit_code)),
                            ),
                            member("kind", CanonicalJson::string("exit")),
                        ])
                    }
                },
            ));
        }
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
        if self.outcomes.is_some() {
            body_with_schema(Self::SCHEMA_WITH_OUTCOME_SET, members)
        } else if self.outcome_selection.is_some() {
            body_with_schema(Self::SCHEMA_WITH_SELECTION_EVIDENCE, members)
        } else if self.outcome.is_some() {
            body_with_schema(Self::SCHEMA_WITH_OUTCOME, members)
        } else {
            body_with_schema(Self::SCHEMA, members)
        }
    }
}

// clone-accepted: the versioned ActivationResolution decoder must retain its own layout and compatibility checks independently of ReuseDecision's similar schema dispatcher.
fn resolution_schema(body: &CanonicalJson) -> Result<i32, RecordDecodeError> {
    let members = body.members().ok_or(RecordDecodeError::NotARecordBody)?;
    let schema = members
        .iter()
        .find(|(name, _)| name == "schema")
        .map(|(_, value)| value)
        .ok_or_else(|| RecordDecodeError::MissingMember("schema".to_owned()))?
        .integral()
        .ok_or_else(|| RecordDecodeError::UnexpectedShape {
            member: "schema".to_owned(),
            expected: "an integer",
        })?;
    match schema {
        value if value == i64::from(ActivationResolution::SCHEMA) => {
            Ok(ActivationResolution::SCHEMA)
        }
        value if value == i64::from(ActivationResolution::SCHEMA_WITH_OUTCOME) => {
            Ok(ActivationResolution::SCHEMA_WITH_OUTCOME)
        }
        value if value == i64::from(ActivationResolution::SCHEMA_WITH_SELECTION_EVIDENCE) => {
            Ok(ActivationResolution::SCHEMA_WITH_SELECTION_EVIDENCE)
        }
        value if value == i64::from(ActivationResolution::SCHEMA_WITH_OUTCOME_SET) => {
            Ok(ActivationResolution::SCHEMA_WITH_OUTCOME_SET)
        }
        _ => Err(RecordDecodeError::UnsupportedSchema(schema)),
    }
}

fn resolution_outcome(
    reader: &BodyReader<'_>,
    schema: i32,
) -> Result<(Option<Name>, Option<OutcomeSelectionEvidence>), RecordDecodeError> {
    let outcome = optional_outcome(reader)?;
    let selection = optional_outcome_selection(reader)?;
    match (schema, outcome, selection) {
        (ActivationResolution::SCHEMA, None, None) => Ok((None, None)),
        (ActivationResolution::SCHEMA, _, _) => Err(RecordDecodeError::Malformed(
            "schema 1 ActivationResolution cannot state an outcome".to_owned(),
        )),
        (ActivationResolution::SCHEMA_WITH_OUTCOME, Some(outcome), None) => {
            Ok((Some(outcome), None))
        }
        (ActivationResolution::SCHEMA_WITH_OUTCOME, _, Some(_)) => {
            Err(RecordDecodeError::Malformed(
                "schema 2 ActivationResolution cannot state outcome selection evidence".to_owned(),
            ))
        }
        (ActivationResolution::SCHEMA_WITH_SELECTION_EVIDENCE, Some(outcome), Some(selection)) => {
            Ok((Some(outcome), Some(selection)))
        }
        (ActivationResolution::SCHEMA_WITH_OUTCOME, None, None)
        | (ActivationResolution::SCHEMA_WITH_SELECTION_EVIDENCE, None, _) => {
            Err(RecordDecodeError::MissingMember("outcome".to_owned()))
        }
        (ActivationResolution::SCHEMA_WITH_SELECTION_EVIDENCE, Some(_), None) => Err(
            RecordDecodeError::MissingMember("outcome_selection".to_owned()),
        ),
        (ActivationResolution::SCHEMA_WITH_OUTCOME_SET, None, Some(selection)) => {
            Ok((None, Some(selection)))
        }
        (ActivationResolution::SCHEMA_WITH_OUTCOME_SET, Some(_), _) => {
            Err(RecordDecodeError::Malformed(
                "schema 4 ActivationResolution states an outcome set, never one outcome".to_owned(),
            ))
        }
        (ActivationResolution::SCHEMA_WITH_OUTCOME_SET, None, None) => Err(
            RecordDecodeError::MissingMember("outcome_selection".to_owned()),
        ),
        _ => Err(RecordDecodeError::UnsupportedSchema(i64::from(schema))),
    }
}

/// The schema-4 outcome set: required there as a strictly sorted array of
/// distinct names, and absent from every earlier layout.
fn resolution_outcome_set(
    reader: &BodyReader<'_>,
    schema: i32,
) -> Result<Option<BTreeSet<Name>>, RecordDecodeError> {
    if schema != ActivationResolution::SCHEMA_WITH_OUTCOME_SET {
        if reader.optional_member("outcomes").is_some() {
            return Err(RecordDecodeError::Malformed(format!(
                "schema {schema} ActivationResolution cannot state an outcome set"
            )));
        }
        return Ok(None);
    }
    let labels = reader
        .array("outcomes")?
        .iter()
        .map(|value| {
            value
                .text()
                .and_then(|text| Name::new(text).ok())
                .ok_or_else(|| BodyReader::wrong_shape("outcomes", "authored outcome names"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if labels.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(BodyReader::wrong_shape(
            "outcomes",
            "a strictly sorted set of distinct outcome names",
        ));
    }
    Ok(Some(labels.into_iter().collect()))
}

fn optional_outcome_selection(
    reader: &BodyReader<'_>,
) -> Result<Option<OutcomeSelectionEvidence>, RecordDecodeError> {
    reader
        .optional_member("outcome_selection")
        .map(|value| {
            BodyReader::item("outcome_selection", value, |selection| {
                let kind = selection.text("kind")?;
                match kind {
                    "value" => {
                        if selection.optional_member("exit_code").is_some() {
                            return Err(BodyReader::wrong_shape(
                                "exit_code",
                                "absent for value selection",
                            ));
                        }
                        Ok(OutcomeSelectionEvidence::Value)
                    }
                    "exit" => {
                        let code = selection.integral("exit_code")?;
                        let exit_code = i32::try_from(code).map_err(|_| {
                            BodyReader::wrong_shape("exit_code", "an i32 physical exit code")
                        })?;
                        Ok(OutcomeSelectionEvidence::Exit { exit_code })
                    }
                    _ => Err(RecordDecodeError::UnreadableValue {
                        member: "kind".to_owned(),
                        value: kind.to_owned(),
                    }),
                }
            })
        })
        .transpose()
}

fn optional_outcome(reader: &BodyReader<'_>) -> Result<Option<Name>, RecordDecodeError> {
    reader
        .optional_text("outcome")?
        .map(|value| {
            Name::new(value).map_err(|_| RecordDecodeError::UnreadableValue {
                member: "outcome".to_owned(),
                value: value.to_owned(),
            })
        })
        .transpose()
}

/// The slot values one recorded `ActivationResolution` body states, by name.
///
/// A second, narrower projection beside [`ActivationResolutionFacts`] rather
/// than a widening of it: that one answers the frontier's questions, and this
/// one answers substitution's — *what values would be copied*. Neither
/// reconstructs a whole [`SlotCandidate`], because the body states each
/// slot's value and not its declared kind, and choosing a kind the body never
/// stated is exactly the invention a decoder must not perform.
///
/// # Errors
///
/// Returns [`RecordDecodeError`] when the body is not one this build can read,
/// or names a value that is not a content identity.
pub fn recorded_slot_values(bytes: &[u8]) -> Result<Vec<(Name, ContentDigest)>, RecordDecodeError> {
    let body = parsed(bytes)?;
    let schema = resolution_schema(&body)?;
    BodyReader::of_record_projection_schema(&body, schema, |reader| {
        resolution_outcome(reader, schema)?;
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

#[cfg(test)]
mod outcome_set_tests {
    use super::*;

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn resolution() -> ActivationResolution {
        ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            ActivationId::generate(),
            Basis::Waking(WakingId::generate()),
            Vec::new(),
        )
    }

    #[test]
    fn a_classified_set_round_trips_as_schema_four_including_the_empty_set() {
        for labels in [BTreeSet::new(), BTreeSet::from([name("api"), name("auth")])] {
            let classified = resolution().with_exit_outcome_set(labels.clone(), 1);
            assert_eq!(classified.outcomes(), Some(&labels));
            assert_eq!(classified.outcome(), None);
            let bytes = classified.to_canonical_bytes();
            let text = String::from_utf8(bytes.clone()).unwrap();
            assert!(text.contains("\"schema\":4"), "{text}");
            let facts = ActivationResolutionFacts::decode(&bytes).unwrap();
            assert_eq!(facts.outcomes(), Some(&labels));
            assert_eq!(facts.outcome(), None);
            assert_eq!(
                facts.outcome_selection(),
                Some(OutcomeSelectionEvidence::Exit { exit_code: 1 })
            );
            let (id, references) =
                ActivationResolution::content_references_from_body(&bytes).unwrap();
            assert_eq!(id, classified.id());
            assert!(references.is_empty());
        }
    }

    #[test]
    fn a_singleton_or_unclassified_layout_keeps_its_own_schema_and_no_set() {
        let plain = resolution();
        let facts = ActivationResolutionFacts::decode(&plain.to_canonical_bytes()).unwrap();
        assert_eq!(facts.outcomes(), None);
        let singleton = resolution()
            .with_exit_outcome_set(BTreeSet::from([name("x")]), 0)
            .with_exit_outcome(name("pass"), 0);
        assert_eq!(singleton.outcomes(), None);
        let text = String::from_utf8(singleton.to_canonical_bytes()).unwrap();
        assert!(text.contains("\"schema\":3"), "{text}");
        assert_eq!(
            resolution()
                .with_exit_outcome_set(BTreeSet::new(), 0)
                .with_outcome(name("pass"))
                .outcomes(),
            None
        );
        assert_eq!(
            resolution()
                .with_exit_outcome_set(BTreeSet::new(), 0)
                .with_value_outcome(name("pass"))
                .outcomes(),
            None
        );
    }

    #[test]
    fn a_malformed_outcome_set_is_refused() {
        let classified =
            resolution().with_exit_outcome_set(BTreeSet::from([name("a"), name("b")]), 0);
        let text = String::from_utf8(classified.to_canonical_bytes()).unwrap();
        let unsorted = text.replace("[\"a\",\"b\"]", "[\"b\",\"a\"]");
        assert!(ActivationResolutionFacts::decode(unsorted.as_bytes()).is_err());
        let not_names = text.replace("[\"a\",\"b\"]", "[1]");
        assert!(ActivationResolutionFacts::decode(not_names.as_bytes()).is_err());
        let with_outcome = text.replace("\"outcomes\"", "\"outcome\":\"a\",\"outcomes\"");
        assert!(ActivationResolutionFacts::decode(with_outcome.as_bytes()).is_err());
        let without_selection = text.replace(
            ",\"outcome_selection\":{\"exit_code\":0,\"kind\":\"exit\"}",
            "",
        );
        assert_ne!(without_selection, text);
        assert!(ActivationResolutionFacts::decode(without_selection.as_bytes()).is_err());
        let legacy = String::from_utf8(resolution().to_canonical_bytes())
            .unwrap()
            .replace("\"slot\"", "\"outcomes\":[],\"slot\"");
        assert!(ActivationResolutionFacts::decode(legacy.as_bytes()).is_err());
    }
}
