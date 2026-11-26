//! What exact-reuse planning decided for one Activation, and why.
//!
//! The precedent is [`crate::BoundaryFailure`] and [`crate::StdioFragment`],
//! and the shape is deliberately the same: a durable detail beside a fact no
//! existing family can carry, added as new bytes rather than by widening one.
//!
//! # Minted only where nothing else can answer
//!
//! `docs/persistence-schema-freeze-requirements.md` treats the `Waking` as the
//! whole of the launch-authorization boundary, and adding a second record for a
//! question one record already answers is exactly what that boundary refuses.
//! So this family is minted in precisely the two places a `Waking` cannot
//! speak:
//!
//! - a **hit**, where there is no `Waking` at all, because no process ran; and
//! - an `exact` **miss**, where the `Waking` records *that* planning missed and
//!   has nowhere to record *which* eligibility test refused.
//!
//! A Summon declaring `reuse = "never"` mints none. Its miss is explained by
//! the resolved `reuse` keyword the elaborated graph already carries plus the
//! absence of any decision here — an absence that is an answer, not a gap.
//!
//! # The two admission groups
//!
//! A miss is admitted in the same transaction as the `Waking` it explains
//! ([`crate::record_waking`]), because a miss is only true of the attempt it
//! authorized. A hit is admitted in the same transaction as the
//! `ActivationResolution` it produced ([`record_substitution`]) — the whole of
//! the substitution's history, atomically, with no `Waking` and no
//! `WakingResult` anywhere in it.
//!
//! # A hit is never itself a source
//!
//! A substituted Activation mints no `Waking`, and the key→source projection
//! reads `Waking` records. So a substitution chain resolves to the physical
//! attempt by construction rather than by a rule that could be forgotten.

use crate::activation::ReuseOutcome;
use crate::exec_records::{ActivationResolution, first_absent};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, activation_observation_members, body_with_schema,
    current_timestamp, member, optional_timestamp, parsed, record_identity,
};
use crate::reuse_key::ReuseKey;
use giwri_domain::CanonicalJson;
use giwri_domain::{
    ActivationId, DigestDomain, ExecutionContinuationId, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction as _,
    StoreError,
};
use std::fmt;

/// Why exact-reuse planning did not substitute.
///
/// A closed set, because a reason nothing can name is a reason an operator
/// cannot act on. Two of these are reached before a key even exists, and three
/// are properties of the candidates the projection found.
///
/// `source_unresolved` is deliberately absent: an unresolved Activation has no
/// `ActivationResolution`, so it never enters the candidate set and there is no
/// moment at which it could be refused. `source_faulted` is likewise absent —
/// nothing in this tree records a fault intervention on a Waking yet, so
/// minting a reason for it would be reserving a spelling for a condition no
/// history can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MissReason {
    /// This is a retry, and a retry never substitutes: the attempt exists
    /// because the Activation is being tried *again*, and answering it from a
    /// prior result would be declining to retry at all.
    RetryAttempt,
    /// The provider could not identify the userspace it realized, so there is
    /// no comparable execution contract and therefore no key. The engine never
    /// strengthens a provider's claim.
    WeakRuntimeIdentity,
    /// No eligible prior resolution shares this key.
    NoSource,
    /// A prior resolution shares this key and its attempt ran without kernel
    /// isolation, where the process-visible contract is not what was enforced.
    SourceUnconfined,
    /// A prior resolution shares this key and at least one of its slot values
    /// is not present in this store.
    SourceAbsent,
}

impl MissReason {
    /// Every reason, in the order the vocabulary is stated.
    pub const ALL: [Self; 5] = [
        Self::RetryAttempt,
        Self::WeakRuntimeIdentity,
        Self::NoSource,
        Self::SourceUnconfined,
        Self::SourceAbsent,
    ];

    /// The stable spelling this reason is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::RetryAttempt => "retry_attempt",
            Self::WeakRuntimeIdentity => "weak_runtime_identity",
            Self::NoSource => "no_source",
            Self::SourceUnconfined => "source_unconfined",
            Self::SourceAbsent => "source_absent",
        }
    }

    /// The reason a recorded spelling names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|reason| reason.keyword() == value)
    }
}

impl fmt::Display for MissReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// What planning answered, with everything the answer needs to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReuseAnswer {
    /// `source` is the prior `ActivationResolution` whose values were
    /// substituted. The schema-1 `witnesses` count distinct slot-value vectors;
    /// schema 2 counts distinct selected-outcome-and-slot vectors.
    ///
    /// `witnesses > 1` is recorded evidence that an `exact` assertion was
    /// false: one program produced more than one answer. It is not an
    /// integrity failure — a key is a claim about a program, not a record
    /// identity, so the same-identity/different-body law has no jurisdiction —
    /// and every one of those facts is kept. What the engine does is choose
    /// deterministically and say how many it chose among.
    Hit {
        /// The prior resolution the values came from.
        source: RecordId,
        /// How many distinct witnesses the eligible sources held, as defined
        /// by this decision's record schema.
        witnesses: u32,
    },
    /// Planning did not substitute, for this reason.
    Miss {
        /// Which eligibility test refused.
        reason: MissReason,
    },
}

impl ReuseAnswer {
    /// The decision this answer is.
    #[must_use]
    pub const fn outcome(self) -> ReuseOutcome {
        match self {
            Self::Hit { .. } => ReuseOutcome::Hit,
            Self::Miss { .. } => ReuseOutcome::Miss,
        }
    }

    /// The prior resolution substituted, when this is a hit.
    #[must_use]
    pub const fn source(self) -> Option<RecordId> {
        match self {
            Self::Hit { source, .. } => Some(source),
            Self::Miss { .. } => None,
        }
    }

    /// Why planning refused, when this is a miss.
    #[must_use]
    pub const fn reason(self) -> Option<MissReason> {
        match self {
            Self::Miss { reason } => Some(reason),
            Self::Hit { .. } => None,
        }
    }
}

impl fmt::Display for ReuseAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hit { source, witnesses } => write!(
                f,
                "substituted from {source}; the exact claim has {witnesses} distinct witnesses"
            ),
            Self::Miss { reason } => write!(f, "no substitution: {reason}"),
        }
    }
}

/// One Activation's exact-reuse decision, as a durable fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReuseDecision {
    id: RecordId,
    activation: ActivationId,
    continuation: Option<ExecutionContinuationId>,
    observed_at: Option<ObservationTimestamp>,
    key: Option<ReuseKey>,
    answer: ReuseAnswer,
    outcome_witnesses: bool,
}

impl ReuseDecision {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::ReuseDecision;
    /// The legacy layout, whose hit witness count compares slot values.
    pub const SCHEMA: i32 = 1;
    /// The layout whose hit witness count compares selected outcomes and slots.
    pub const SCHEMA_WITH_OUTCOME_WITNESSES: i32 = 2;

    /// The decision `answer` reached for `activation`, against `key`.
    ///
    /// `key` is absent for exactly one answer — a weak realization identity,
    /// where no contract could be computed — and present for every other,
    /// including the retry refusal that never performed a lookup.
    #[must_use]
    pub fn new(
        id: RecordId,
        activation: ActivationId,
        key: Option<ReuseKey>,
        answer: ReuseAnswer,
    ) -> Self {
        Self::new_at(id, activation, key, answer, current_timestamp())
    }

    /// Creates a reuse decision with an explicit chronology value.
    #[must_use]
    pub const fn new_at(
        id: RecordId,
        activation: ActivationId,
        key: Option<ReuseKey>,
        answer: ReuseAnswer,
        observed_at: ObservationTimestamp,
    ) -> Self {
        Self {
            id,
            activation,
            continuation: None,
            observed_at: Some(observed_at),
            key,
            answer,
            outcome_witnesses: false,
        }
    }

    /// Assigns this reuse decision to its owning continuation.
    #[must_use]
    pub fn in_continuation(mut self, continuation: ExecutionContinuationId) -> Self {
        self.continuation = Some(continuation);
        self
    }

    /// Creates a hit whose witness count includes selected outcomes.
    #[must_use]
    pub fn hit_with_outcome_witnesses(
        id: RecordId,
        activation: ActivationId,
        key: Option<ReuseKey>,
        source: RecordId,
        witnesses: u32,
    ) -> Self {
        let mut decision = Self::new(id, activation, key, ReuseAnswer::Hit { source, witnesses });
        decision.outcome_witnesses = true;
        decision
    }

    /// Whether this hit counts selected outcomes as part of each witness.
    #[must_use]
    pub const fn uses_outcome_witnesses(&self) -> bool {
        self.outcome_witnesses
    }

    /// This record's own identity, which is never the Activation's.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The Activation this decision was reached for.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The continuation that owns this reuse decision, when recorded.
    #[must_use]
    pub const fn continuation(&self) -> Option<ExecutionContinuationId> {
        self.continuation
    }

    /// When this reuse decision was observed; absent only on legacy bodies.
    #[must_use]
    pub const fn observed_at(&self) -> Option<ObservationTimestamp> {
        self.observed_at
    }

    /// The execution contract the decision was reached against.
    #[must_use]
    pub const fn key(&self) -> Option<ReuseKey> {
        self.key
    }

    /// What was decided.
    #[must_use]
    pub const fn answer(&self) -> ReuseAnswer {
        self.answer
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
            "outcome",
            CanonicalJson::string(self.answer.outcome().keyword()),
        ));
        // Every optional member is absent rather than null, for the reason
        // every other family's is: a null would claim the fact exists and went
        // unstated, and each absence here means something exact — no
        // comparable contract, no refusal, no substitution.
        if let Some(key) = self.key {
            members.push(member("key", CanonicalJson::string(key.to_string())));
        }
        match self.answer {
            ReuseAnswer::Hit { source, witnesses } => {
                members.push(member("source", CanonicalJson::string(source.to_string())));
                members.push(member(
                    "witnesses",
                    CanonicalJson::saturating_integer(i128::from(witnesses)),
                ));
            }
            ReuseAnswer::Miss { reason } => {
                members.push(member("reason", CanonicalJson::string(reason.keyword())));
            }
        }
        let schema = if self.outcome_witnesses {
            Self::SCHEMA_WITH_OUTCOME_WITNESSES
        } else {
            Self::SCHEMA
        };
        body_with_schema(schema, members)
    }

    /// The decision one recorded body states.
    ///
    /// Beside [`Self::to_canonical_bytes`], which it inverts exactly. Every
    /// member the family admits is claimed here, so a body stating anything
    /// else is refused rather than read past — and a body whose outcome and
    /// detail members disagree is refused rather than reconciled.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, names nothing this build admits — an `id` of another
    /// record family, or a `source` that is not an `ActivationResolution`,
    /// included — or is a member this family never wrote.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let parsed_body = parsed(bytes)?;
        let schema = reuse_decision_schema(&parsed_body)?;
        BodyReader::of_record_schema(&parsed_body, schema, |reader| {
            let outcome = reader.named("outcome", ReuseOutcome::from_keyword)?;
            let answer = match outcome {
                ReuseOutcome::Hit => ReuseAnswer::Hit {
                    source: reader.named("source", |id| {
                        id.parse::<RecordId>()
                            .ok()
                            .filter(|record| record.kind() == RecordKind::ActivationResolution)
                    })?,
                    witnesses: u32::try_from(reader.count("witnesses")?)
                        .map_err(|_| BodyReader::wrong_shape("witnesses", "a witness count"))?,
                },
                ReuseOutcome::Miss => ReuseAnswer::Miss {
                    reason: reader.named("reason", MissReason::of_keyword)?,
                },
            };
            if schema == Self::SCHEMA_WITH_OUTCOME_WITNESSES
                && !matches!(answer, ReuseAnswer::Hit { .. })
            {
                return Err(RecordDecodeError::Malformed(
                    "schema 2 ReuseDecision must be a hit".to_owned(),
                ));
            }
            Ok(Self {
                id: record_identity(reader, RecordKind::ReuseDecision)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                continuation: reader.optional_continuation()?,
                observed_at: optional_timestamp(reader, "observed_at")?,
                key: reader
                    .optional_text("key")?
                    .map(|value| {
                        ReuseKey::of_recorded(value).ok_or_else(|| {
                            RecordDecodeError::UnreadableValue {
                                member: "key".to_owned(),
                                value: value.to_owned(),
                            }
                        })
                    })
                    .transpose()?,
                answer,
                outcome_witnesses: schema == Self::SCHEMA_WITH_OUTCOME_WITNESSES,
            })
        })
    }
}

// clone-accepted: the ReuseDecision schema switch owns its layout refusals separately from ActivationResolution's independently versioned decoder.
fn reuse_decision_schema(body: &CanonicalJson) -> Result<i32, RecordDecodeError> {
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
        value if value == i64::from(ReuseDecision::SCHEMA) => Ok(ReuseDecision::SCHEMA),
        value if value == i64::from(ReuseDecision::SCHEMA_WITH_OUTCOME_WITNESSES) => {
            Ok(ReuseDecision::SCHEMA_WITH_OUTCOME_WITNESSES)
        }
        _ => Err(RecordDecodeError::UnsupportedSchema(schema)),
    }
}

/// Why a substitution group would not have been one truthful fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubstitutionGroupError {
    /// The decision and the resolution name different Activations.
    DivergentActivation {
        /// The Activation the decision was reached for.
        decision: ActivationId,
        /// The Activation the resolution settles.
        resolution: ActivationId,
    },
    /// The decision is a miss, and a miss substitutes nothing.
    NotAHit {
        /// Why the decision refused.
        reason: MissReason,
    },
    /// The resolution's basis is not a substitution at all.
    NotASubstitution,
    /// The decision's source and the resolution's basis are different records.
    SourceMismatch {
        /// The source the decision names.
        decision: RecordId,
        /// The source the resolution's basis names.
        resolution: RecordId,
    },
    /// The decision and resolution are not assigned to the same continuation.
    MismatchedContinuation {
        /// The continuation assigned to the decision.
        decision: Option<ExecutionContinuationId>,
        /// The continuation assigned to the resolution.
        resolution: Option<ExecutionContinuationId>,
    },
    /// The source this group substitutes from is not admitted in this
    /// registry. History that names a fact the store cannot produce is
    /// unreadable authority, whatever its bytes say.
    SourceNotAdmitted {
        /// The source that could not be found.
        source: RecordId,
    },
    /// The admitted source cannot be read as an attempt-based resolution.
    SourceUnreadable {
        /// The source that could not be decoded.
        source: RecordId,
        /// Why its bytes could not establish provenance.
        detail: String,
    },
    /// Outcome-only records do not carry enough selector evidence to prove
    /// that an exit-selected outcome is reusable.
    OutcomeEvidenceUnavailable {
        /// The source whose selected outcome lacks exit-code evidence.
        source: RecordId,
    },
    /// The substituted outcome differs from the admitted source outcome.
    SelectedOutcomeMismatch {
        /// The source whose outcome was selected.
        source: RecordId,
    },
    /// A slot value this resolution exposes is no longer present. Residency was
    /// checked at lookup and is not *held*, so a reclamation between the two is
    /// an ordinary refusal rather than a partial group.
    ValueAbsent {
        /// The first value the store could not produce.
        value: giwri_domain::ContentDigest,
    },
}

impl fmt::Display for SubstitutionGroupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DivergentActivation {
                decision,
                resolution,
            } => write!(
                f,
                "the decision was reached for {decision} and the resolution settles {resolution}"
            ),
            Self::NotAHit { reason } => write!(
                f,
                "the decision is a miss ({reason}), and a miss resolves no Activation"
            ),
            Self::NotASubstitution => f.write_str(
                "the resolution is based on an attempt, and a substitution group records no \
                 attempt",
            ),
            Self::SourceMismatch {
                decision,
                resolution,
            } => write!(
                f,
                "the decision substituted from {decision} and the resolution is based on \
                 {resolution}"
            ),
            Self::MismatchedContinuation {
                decision,
                resolution,
            } => write!(
                f,
                "the reuse decision belongs to continuation {decision:?} but the resolution belongs to {resolution:?}"
            ),
            Self::SourceNotAdmitted { source } => write!(
                f,
                "no admitted record is {source}; a substitution cannot precede the resolution it \
                 copies"
            ),
            Self::SourceUnreadable { source, detail } => {
                write!(
                    f,
                    "admitted source {source} is not a readable attempt resolution: {detail}"
                )
            }
            Self::OutcomeEvidenceUnavailable { source } => write!(
                f,
                "source {source} has a selected outcome but no recorded selector evidence, so exact reuse cannot prove an exit-selected outcome"
            ),
            Self::SelectedOutcomeMismatch { source } => write!(
                f,
                "the substituted resolution changes the selected outcome of source {source}"
            ),
            Self::ValueAbsent { value } => write!(
                f,
                "{value} is no longer present, so this resolution would name content the store \
                 cannot provide"
            ),
        }
    }
}

impl std::error::Error for SubstitutionGroupError {}

/// Why recording a substitution did not succeed.
#[derive(Debug)]
pub enum SubstitutionError {
    /// The records would not have described one truthful fact.
    Group(SubstitutionGroupError),
    /// The store could not make the records durable.
    Storage(StoreError),
}

// clone-accepted: mirrors ExecutionRecordError's Display and source by hand; the substitution group error is its own type and the crate writes error impls out rather than generating them
impl fmt::Display for SubstitutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Group(error) => error.fmt(f),
            Self::Storage(error) => error.fmt(f),
        }
    }
}

// clone-accepted: mirrors ExecutionRecordError's source(); kept literal with the Display above
impl std::error::Error for SubstitutionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Group(error) => Some(error),
            Self::Storage(error) => Some(error),
        }
    }
}

impl From<StoreError> for SubstitutionError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

impl From<SubstitutionGroupError> for SubstitutionError {
    fn from(value: SubstitutionGroupError) -> Self {
        Self::Group(value)
    }
}

/// Records one substitution: the decision that reached it and the current-run
/// resolution it produced, atomically.
///
/// The sibling of [`crate::record_terminal`], and deliberately not a branch of
/// it: that entry point requires a `WakingResult` and proves the attempt was
/// launch-authorized, and a substitution has neither an attempt nor an
/// authorization to prove. What it *does* inherit is the obligation that comes
/// before every admission — every value the bodies reference is present before
/// either identity is admitted, checked through the same shared primitive the
/// terminal path uses.
///
/// # Errors
///
/// Returns [`SubstitutionError::Group`] when the records would not describe one
/// truthful fact — decided before anything is preserved — and
/// [`SubstitutionError::Storage`] when the group could not become durable.
pub fn record_substitution<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    decision: &ReuseDecision,
    resolution: &ActivationResolution,
) -> Result<Finalized, SubstitutionError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let source = agree(decision, resolution)?;
    // The source must be admitted history here: a resolution copying values
    // from a record this store never accepted would be a fact with no
    // provenance, and the projection that found it read this same registry.
    let registered = registry
        .lookup(source)?
        .ok_or(SubstitutionGroupError::SourceNotAdmitted { source })?;
    let source_bytes = content.load(&registered.digest())?;
    let source_facts = crate::exec_records::ActivationResolutionFacts::decode(&source_bytes)
        .map_err(|error| SubstitutionGroupError::SourceUnreadable {
            source,
            detail: error.to_string(),
        })?;
    if source_facts.id() != source || source_facts.basis().waking().is_none() {
        return Err(SubstitutionGroupError::SourceUnreadable {
            source,
            detail: "the source is not an attempt-based resolution with this identity".to_owned(),
        }
        .into());
    }
    if source_facts.outcome() != resolution.outcome() {
        return Err(SubstitutionGroupError::SelectedOutcomeMismatch { source }.into());
    }
    // Schema 2 carries only a name. Without the selector and, for exit gates,
    // the observed exit code, reusing it could select a different gate answer.
    if source_facts.outcome().is_some() {
        return Err(SubstitutionGroupError::OutcomeEvidenceUnavailable { source }.into());
    }
    if let Some(value) = first_absent(content, resolution.referenced_values())? {
        return Err(SubstitutionGroupError::ValueAbsent { value }.into());
    }

    let decided = decision.to_canonical_bytes();
    let resolved = resolution.to_canonical_bytes();
    let decision_body = content.preserve(ReuseDecision::DOMAIN, &decided)?;
    let resolution_body = content.preserve(ActivationResolution::DOMAIN, &resolved)?;
    let mut transaction = registry.begin()?;
    transaction.admit(decision.id(), decision_body)?;
    transaction.admit(resolution.id(), resolution_body)?;
    Ok(transaction.finalize()?)
}

/// Refuses a pairing in which the decision and the resolution would disagree,
/// answering with the source both of them name.
fn agree(
    decision: &ReuseDecision,
    resolution: &ActivationResolution,
) -> Result<RecordId, SubstitutionGroupError> {
    if decision.continuation() != resolution.continuation() {
        return Err(SubstitutionGroupError::MismatchedContinuation {
            decision: decision.continuation(),
            resolution: resolution.continuation(),
        });
    }
    if decision.activation() != resolution.activation() {
        return Err(SubstitutionGroupError::DivergentActivation {
            decision: decision.activation(),
            resolution: resolution.activation(),
        });
    }
    let ReuseAnswer::Hit { source, .. } = decision.answer() else {
        return Err(SubstitutionGroupError::NotAHit {
            reason: decision
                .answer()
                .reason()
                .expect("an answer that is not a hit is a miss"),
        });
    };
    let Some(basis) = resolution.basis().source() else {
        return Err(SubstitutionGroupError::NotASubstitution);
    };
    if basis != source {
        return Err(SubstitutionGroupError::SourceMismatch {
            decision: source,
            resolution: basis,
        });
    }
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec_records::Basis;
    use crate::slot_observation::SlotCandidate;
    use giwri_domain::{ContentDigest, DigestDomain, WakingId};
    use giwri_grammar::{Name, SlotKind};
    use giwri_store::{LocalObjectStore, MemoryRecordRegistry};
    use tempfile::TempDir;

    fn key() -> ReuseKey {
        ReuseKey::of_recorded(
            &ContentDigest::compute(DigestDomain::ReuseKey, b"a contract").to_string(),
        )
        .expect("a contract digest is a key")
    }

    fn value(bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, bytes)
    }

    fn source() -> RecordId {
        RecordId::generate(RecordKind::ActivationResolution)
    }

    fn without_record_member(bytes: &[u8], name: &str) -> Vec<u8> {
        let parsed = CanonicalJson::parse(bytes).expect("record body parses");
        let mut members = parsed.members().expect("record body is an object").to_vec();
        members.retain(|(member, _)| member != name);
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    fn hit(activation: ActivationId, source: RecordId) -> ReuseDecision {
        ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            activation,
            Some(key()),
            ReuseAnswer::Hit {
                source,
                witnesses: 1,
            },
        )
    }

    fn resolution(activation: ActivationId, source: RecordId) -> ActivationResolution {
        ActivationResolution::of_substitution(
            RecordId::generate(RecordKind::ActivationResolution),
            activation,
            source,
            vec![SlotCandidate::new(
                Name::new("report").unwrap(),
                SlotKind::File,
                value(b"the substituted value"),
            )],
        )
    }

    /// Every miss reason is a spelling somebody can act on, and every one of
    /// them reads back.
    #[test]
    fn every_miss_reason_is_a_stable_recorded_spelling() {
        for reason in MissReason::ALL {
            assert_eq!(MissReason::of_keyword(reason.keyword()), Some(reason));
            assert_eq!(reason.to_string(), reason.keyword());
        }
        assert_eq!(MissReason::of_keyword("source_faulted"), None);
        assert!(format!("{:?}", MissReason::NoSource).contains("NoSource"));
    }

    /// Both answers round-trip whole, and each carries exactly the detail its
    /// own outcome needs.
    #[test]
    fn a_decision_reads_back_as_the_answer_it_recorded() {
        let activation = ActivationId::generate();
        let source = source();
        let decided = hit(activation, source);
        let rendered = String::from_utf8(decided.to_canonical_bytes()).expect("canonical JSON");
        assert!(rendered.contains(r#""schema":1"#));
        assert!(!decided.uses_outcome_witnesses());
        assert_eq!(
            decided
                .observed_at()
                .expect("new fact has a timestamp")
                .clock(),
            giwri_domain::ClockQuality::Unknown
        );
        for expected in [
            format!(r#""activation":"{activation}""#),
            format!(r#""id":"{}""#, decided.id()),
            format!(r#""key":"{}""#, key()),
            r#""outcome":"hit""#.to_owned(),
            format!(r#""source":"{source}""#),
            r#""witnesses":1"#.to_owned(),
        ] {
            assert!(
                rendered.contains(&expected),
                "missing {expected} in {rendered}"
            );
        }
        assert!(!rendered.contains("reason"), "a hit refused nothing");
        assert_eq!(
            ReuseDecision::decode(&decided.to_canonical_bytes()).expect("a decision reads back"),
            decided
        );
        let legacy = without_record_member(&decided.to_canonical_bytes(), "observed_at");
        let decoded_legacy = ReuseDecision::decode(&legacy)
            .expect("legacy decision reads without an invented timestamp");
        assert_eq!(decoded_legacy.observed_at(), None);
        assert_eq!(decoded_legacy.to_canonical_bytes(), legacy);
        let malformed = String::from_utf8(decided.to_canonical_bytes())
            .expect("canonical JSON")
            .replace("\"clock\":\"unknown\"", "\"clock\":\"untrusted\"");
        assert!(ReuseDecision::decode(malformed.as_bytes()).is_err());
        assert_eq!(
            decided.continuation(),
            None,
            "legacy decisions remain readable"
        );

        let continuation = ExecutionContinuationId::generate();
        let owned = decided.clone().in_continuation(continuation);
        let owned_bytes = owned.to_canonical_bytes();
        let owned_read = ReuseDecision::decode(&owned_bytes).expect("ownership reads back");
        assert_eq!(owned_read, owned);
        assert_eq!(owned_read.continuation(), Some(continuation));
        let foreign_owner = RecordId::generate(RecordKind::Activation).to_string();
        let malformed_owner = String::from_utf8(owned_bytes)
            .expect("canonical JSON is UTF-8")
            .replace(&continuation.to_string(), &foreign_owner);
        assert_eq!(
            ReuseDecision::decode(malformed_owner.as_bytes())
                .expect_err("a malformed typed owner is refused"),
            RecordDecodeError::UnreadableValue {
                member: "continuation".to_owned(),
                value: foreign_owner,
            }
        );
        assert_eq!(decided.activation(), activation);
        assert_eq!(decided.key(), Some(key()));
        assert_eq!(decided.answer().source(), Some(source));
        assert_eq!(decided.answer().reason(), None);
        assert_eq!(decided.answer().outcome(), ReuseOutcome::Hit);
        assert!(
            decided
                .answer()
                .to_string()
                .contains("1 distinct witnesses")
        );
        assert!(format!("{decided:?}").contains("ReuseDecision"));
        assert_eq!(decided, decided.clone());

        // A weak realization identity yields no key at all, so a miss reached
        // before one exists records none — absent rather than null.
        let missed = ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            activation,
            None,
            ReuseAnswer::Miss {
                reason: MissReason::WeakRuntimeIdentity,
            },
        );
        let rendered = String::from_utf8(missed.to_canonical_bytes()).expect("canonical JSON");
        assert!(rendered.contains(r#""reason":"weak_runtime_identity""#));
        assert!(rendered.contains(r#""outcome":"miss""#));
        assert!(!rendered.contains(r#""key""#));
        assert!(!rendered.contains("witnesses"));
        assert_eq!(
            ReuseDecision::decode(&missed.to_canonical_bytes()).expect("a miss reads back"),
            missed
        );
        assert_eq!(missed.continuation(), None);
        assert_eq!(missed.answer().source(), None);
        assert_eq!(
            missed.answer().reason(),
            Some(MissReason::WeakRuntimeIdentity)
        );
        assert!(missed.answer().to_string().contains("no substitution"));
    }

    #[test]
    fn outcome_witness_schema_round_trips_and_refuses_invalid_versions() {
        let decision = ReuseDecision::hit_with_outcome_witnesses(
            RecordId::generate(RecordKind::ReuseDecision),
            ActivationId::generate(),
            Some(key()),
            source(),
            2,
        );
        let bytes = decision.to_canonical_bytes();
        let rendered = String::from_utf8(bytes.clone()).expect("canonical JSON");
        assert!(rendered.contains(r#""schema":2"#));
        let decoded = ReuseDecision::decode(&bytes).expect("schema-2 hit reads back");
        assert!(decoded.uses_outcome_witnesses());
        assert_eq!(decoded.answer(), decision.answer());

        let invalid_schema = rendered.replace(r#""schema":2"#, r#""schema":3"#);
        assert!(ReuseDecision::decode(invalid_schema.as_bytes()).is_err());
        let schema_one_miss = ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            ActivationId::generate(),
            Some(key()),
            ReuseAnswer::Miss {
                reason: MissReason::NoSource,
            },
        );
        let schema_two_miss = String::from_utf8(schema_one_miss.to_canonical_bytes())
            .expect("canonical JSON")
            .replace(r#""schema":1"#, r#""schema":2"#);
        assert!(ReuseDecision::decode(schema_two_miss.as_bytes()).is_err());
    }

    /// A body naming something this build cannot honour is refused rather than
    /// carried: the values a substitution copies are another *resolution's*.
    #[test]
    fn a_decision_body_that_names_the_wrong_thing_is_refused() {
        let decided = hit(ActivationId::generate(), source());
        let rendered = String::from_utf8(decided.to_canonical_bytes()).expect("canonical JSON");

        let elsewhere = RecordId::generate(RecordKind::Waking);
        let misdirected = rendered.replace(
            &decided.answer().source().unwrap().to_string(),
            &elsewhere.to_string(),
        );
        assert_eq!(
            ReuseDecision::decode(misdirected.as_bytes())
                .expect_err("a Waking record is not a resolution"),
            RecordDecodeError::UnreadableValue {
                member: "source".to_owned(),
                value: elsewhere.to_string(),
            }
        );

        let unkeyed = rendered.replace(&key().to_string(), "not a contract");
        assert_eq!(
            ReuseDecision::decode(unkeyed.as_bytes()).expect_err("that is not a key"),
            RecordDecodeError::UnreadableValue {
                member: "key".to_owned(),
                value: "not a contract".to_owned(),
            }
        );

        let unknown = rendered.replace(r#""outcome":"hit""#, r#""outcome":"substituted""#);
        assert_eq!(
            ReuseDecision::decode(unknown.as_bytes()).expect_err("that is not an outcome"),
            RecordDecodeError::UnreadableValue {
                member: "outcome".to_owned(),
                value: "substituted".to_owned(),
            }
        );

        let uncounted = rendered.replace(r#""witnesses":1"#, r#""witnesses":-1"#);
        assert!(matches!(
            ReuseDecision::decode(uncounted.as_bytes()).expect_err("a witness count is a count"),
            RecordDecodeError::UnexpectedShape { .. }
        ));

        let unbounded = rendered.replace(r#""witnesses":1"#, r#""witnesses":5000000000"#);
        assert_eq!(
            ReuseDecision::decode(unbounded.as_bytes()).expect_err("more witnesses than exist"),
            RecordDecodeError::UnexpectedShape {
                member: "witnesses".to_owned(),
                expected: "a witness count",
            }
        );

        let surplus = rendered.replace(r#""outcome":"hit""#, r#""outcome":"hit","surplus":1"#);
        assert_eq!(
            ReuseDecision::decode(surplus.as_bytes()).expect_err("this family never wrote that"),
            RecordDecodeError::UnclaimedMember("surplus".to_owned())
        );
        assert!(ReuseDecision::decode(b"{").is_err());
    }

    /// The whole of a substitution's history, in one transaction, with every
    /// value present before either identity is admitted.
    #[test]
    fn a_substitution_records_its_decision_and_its_resolution_together() {
        let root = TempDir::new().expect("a temporary root");
        let store =
            ContentStore::new(LocalObjectStore::create(root.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();

        let activation = ActivationId::generate();
        let prior = source();
        let continuation = ExecutionContinuationId::generate();
        let decided = hit(activation, prior).in_continuation(continuation);
        let resolved = resolution(activation, prior).in_continuation(continuation);

        // The source must be admitted history: a resolution copying values
        // from a record this store never accepted has no provenance.
        let refused = record_substitution(&store, &registry, &decided, &resolved)
            .expect_err("the source is not here");
        assert!(matches!(
            refused,
            SubstitutionError::Group(SubstitutionGroupError::SourceNotAdmitted { source }) if source == prior
        ));
        assert!(refused.to_string().contains(&prior.to_string()));
        assert!(std::error::Error::source(&refused).is_some());

        let source_resolution = ActivationResolution::new(
            prior,
            ActivationId::generate(),
            Basis::Waking(WakingId::generate()),
            Vec::new(),
        );
        let admitted = store
            .preserve(
                ActivationResolution::DOMAIN,
                &source_resolution.to_canonical_bytes(),
            )
            .expect("a valid source resolution preserves");
        let mut transaction = registry.begin().expect("a transaction");
        transaction
            .admit(prior, admitted)
            .expect("the source admits");
        transaction.finalize().expect("the source is history");

        // Residency is checked and not held, so a value reclaimed between the
        // lookup and this moment is refused rather than half-recorded.
        let absent = record_substitution(&store, &registry, &decided, &resolved)
            .expect_err("the value is gone");
        assert!(matches!(
            absent,
            SubstitutionError::Group(SubstitutionGroupError::ValueAbsent { value })
                if value == value_of(&resolved)
        ));
        assert!(absent.to_string().contains("no longer present"));
        assert!(
            registry.lookup(decided.id()).expect("a lookup").is_none(),
            "no partial group"
        );

        store
            .preserve(DigestDomain::FileContent, b"the substituted value")
            .expect("the value preserves");
        record_substitution(&store, &registry, &decided, &resolved).expect("the group records");
        assert!(registry.lookup(decided.id()).expect("a lookup").is_some());
        assert!(registry.lookup(resolved.id()).expect("a lookup").is_some());
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .expect("an enumeration")
                .len(),
            0,
            "a substitution records no attempt"
        );
    }

    #[test]
    fn a_substitution_cannot_change_its_admitted_sources_selected_outcome() {
        let root = TempDir::new().expect("a temporary root");
        let store =
            ContentStore::new(LocalObjectStore::create(root.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();
        let activation = ActivationId::generate();
        let source_id = source();
        let source_value = store
            .preserve(DigestDomain::FileContent, b"the substituted value")
            .expect("the value preserves")
            .digest();
        let source_resolution = ActivationResolution::new(
            source_id,
            ActivationId::generate(),
            Basis::Waking(WakingId::generate()),
            vec![SlotCandidate::new(
                Name::new("report").unwrap(),
                SlotKind::File,
                source_value,
            )],
        )
        .with_outcome(Name::new("accepted").unwrap());
        let source_body = store
            .preserve(
                ActivationResolution::DOMAIN,
                &source_resolution.to_canonical_bytes(),
            )
            .expect("source resolution preserves");
        let mut transaction = registry.begin().expect("a transaction");
        transaction
            .admit(source_id, source_body)
            .expect("source admits");
        transaction.finalize().expect("source finalizes");

        let decision = ReuseDecision::hit_with_outcome_witnesses(
            RecordId::generate(RecordKind::ReuseDecision),
            activation,
            Some(key()),
            source_id,
            1,
        );
        let substituted =
            resolution(activation, source_id).with_outcome(Name::new("rejected").unwrap());
        let refused = record_substitution(&store, &registry, &decision, &substituted)
            .expect_err("a hit cannot rewrite its source outcome");
        assert!(
            refused.to_string().contains("selected outcome"),
            "the refusal names the mismatched outcome: {refused}"
        );
        assert!(registry.lookup(decision.id()).expect("a lookup").is_none());
        assert!(
            registry
                .lookup(substituted.id())
                .expect("a lookup")
                .is_none()
        );
    }

    fn value_of(resolution: &ActivationResolution) -> giwri_domain::ContentDigest {
        resolution.referenced_values()[0]
    }

    /// Every way the two records could fail to be one truthful fact, refused
    /// before anything is preserved.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the substitution mismatch matrix proves each divergent pair is refused without a partial admission"
    )]
    fn a_substitution_group_that_does_not_agree_is_refused() {
        let root = TempDir::new().expect("a temporary root");
        let store =
            ContentStore::new(LocalObjectStore::create(root.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();

        let activation = ActivationId::generate();
        let prior = source();
        let elsewhere = ActivationId::generate();

        let refused = record_substitution(
            &store,
            &registry,
            &hit(activation, prior),
            &resolution(elsewhere, prior),
        )
        .expect_err("two Activations are not one outcome");
        assert!(matches!(
            refused,
            SubstitutionError::Group(SubstitutionGroupError::DivergentActivation { .. })
        ));
        assert!(refused.to_string().contains(&activation.to_string()));

        let missed = ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            activation,
            Some(key()),
            ReuseAnswer::Miss {
                reason: MissReason::NoSource,
            },
        );
        let refused =
            record_substitution(&store, &registry, &missed, &resolution(activation, prior))
                .expect_err("a miss resolves nothing");
        assert!(matches!(
            refused,
            SubstitutionError::Group(SubstitutionGroupError::NotAHit {
                reason: MissReason::NoSource
            })
        ));
        assert!(refused.to_string().contains("no_source"));

        let attempted = ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            activation,
            Basis::Waking(giwri_domain::WakingId::generate()),
            Vec::new(),
        );
        let refused = record_substitution(&store, &registry, &hit(activation, prior), &attempted)
            .expect_err("an attempt basis is not a substitution");
        assert!(matches!(
            refused,
            SubstitutionError::Group(SubstitutionGroupError::NotASubstitution)
        ));
        assert!(refused.to_string().contains("records no attempt"));

        let other = source();
        let refused = record_substitution(
            &store,
            &registry,
            &hit(activation, prior),
            &resolution(activation, other),
        )
        .expect_err("the two name different sources");
        assert!(matches!(
            refused,
            SubstitutionError::Group(SubstitutionGroupError::SourceMismatch { .. })
        ));
        assert!(refused.to_string().contains(&other.to_string()));

        let continuation = ExecutionContinuationId::generate();
        let other_continuation = ExecutionContinuationId::generate();
        let refused = record_substitution(
            &store,
            &registry,
            &hit(activation, prior).in_continuation(continuation),
            &resolution(activation, prior).in_continuation(other_continuation),
        )
        .expect_err("the two records must have one continuation owner");
        assert!(matches!(
            refused,
            SubstitutionError::Group(SubstitutionGroupError::MismatchedContinuation {
                decision: Some(found_decision),
                resolution: Some(found_resolution),
            }) if found_decision == continuation && found_resolution == other_continuation
        ));
        assert!(refused.to_string().contains(&continuation.to_string()));
        assert!(
            refused
                .to_string()
                .contains(&other_continuation.to_string())
        );

        let refused = record_substitution(
            &store,
            &registry,
            &hit(activation, prior).in_continuation(continuation),
            &resolution(activation, prior),
        )
        .expect_err("partial ownership is not one truthful atomic group");
        assert!(matches!(
            refused,
            SubstitutionError::Group(SubstitutionGroupError::MismatchedContinuation {
                decision: Some(found_decision),
                resolution: None,
            }) if found_decision == continuation
        ));
        assert!(refused.to_string().contains(&continuation.to_string()));
        assert!(refused.to_string().contains("None"));
        assert!(registry.is_empty(), "nothing was recorded");
    }

    /// A store that cannot answer is not a refusal about the group.
    #[test]
    fn a_storage_failure_is_reported_as_storage_rather_than_as_disagreement() {
        let failure = SubstitutionError::from(giwri_store::StoreError::new(
            "the registry is unreachable",
            giwri_store::StoreErrorKind::UnreadableObjectStore("no such registry".to_owned()),
        ));
        assert!(matches!(failure, SubstitutionError::Storage(_)));
        assert!(failure.to_string().contains("unreachable"));
        assert!(std::error::Error::source(&failure).is_some());
        assert!(format!("{failure:?}").contains("Storage"));
    }

    /// A substitution of a source admitted with exactly `body`.
    fn substitute_over(
        body: impl FnOnce(RecordId, ContentDigest) -> Vec<u8>,
        outcome: Option<&str>,
    ) -> SubstitutionError {
        let root = TempDir::new().expect("a temporary root");
        let store =
            ContentStore::new(LocalObjectStore::create(root.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();
        let activation = ActivationId::generate();
        let source_id = source();
        let value = store
            .preserve(DigestDomain::FileContent, b"the substituted value")
            .expect("the value preserves")
            .digest();
        let preserved = store
            .preserve(ActivationResolution::DOMAIN, &body(source_id, value))
            .expect("source body preserves");
        let mut transaction = registry.begin().expect("a transaction");
        transaction
            .admit(source_id, preserved)
            .expect("source admits");
        transaction.finalize().expect("source finalizes");
        let decision = ReuseDecision::hit_with_outcome_witnesses(
            RecordId::generate(RecordKind::ReuseDecision),
            activation,
            Some(key()),
            source_id,
            1,
        );
        let mut substituted = resolution(activation, source_id);
        if let Some(outcome) = outcome {
            substituted = substituted.with_outcome(Name::new(outcome).unwrap());
        }
        record_substitution(&store, &registry, &decision, &substituted)
            .expect_err("the substitution is refused")
    }

    fn attempt_source(id: RecordId, value: ContentDigest, basis: Basis) -> ActivationResolution {
        ActivationResolution::new(
            id,
            ActivationId::generate(),
            basis,
            vec![SlotCandidate::new(
                Name::new("report").unwrap(),
                SlotKind::File,
                value,
            )],
        )
    }

    #[test]
    fn a_source_that_is_not_a_readable_attempt_resolution_is_refused() {
        let unreadable = [
            substitute_over(|_, _| b"{}".to_vec(), None),
            substitute_over(
                |_, value| {
                    attempt_source(source(), value, Basis::Waking(WakingId::generate()))
                        .to_canonical_bytes()
                },
                None,
            ),
            substitute_over(
                |id, value| {
                    attempt_source(id, value, Basis::Substitution(source())).to_canonical_bytes()
                },
                None,
            ),
        ];
        for refused in unreadable {
            assert!(
                matches!(
                    &refused,
                    SubstitutionError::Group(SubstitutionGroupError::SourceUnreadable { .. })
                ),
                "{refused:?}"
            );
            assert!(
                refused
                    .to_string()
                    .contains("is not a readable attempt resolution"),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_source_outcome_without_selector_evidence_cannot_be_reused() {
        let refused = substitute_over(
            |id, value| {
                attempt_source(id, value, Basis::Waking(WakingId::generate()))
                    .with_outcome(Name::new("accepted").unwrap())
                    .to_canonical_bytes()
            },
            Some("accepted"),
        );
        assert!(
            matches!(
                &refused,
                SubstitutionError::Group(SubstitutionGroupError::OutcomeEvidenceUnavailable { .. })
            ),
            "{refused:?}"
        );
        assert!(
            refused
                .to_string()
                .contains("no recorded selector evidence")
        );
    }

    #[test]
    fn a_decision_without_a_readable_schema_is_refused() {
        let rendered =
            String::from_utf8(hit(ActivationId::generate(), source()).to_canonical_bytes())
                .expect("canonical JSON");
        assert_eq!(
            ReuseDecision::decode(
                rendered
                    .replace(r#""schema":1"#, r#""schemata":1"#)
                    .as_bytes()
            ),
            Err(RecordDecodeError::MissingMember("schema".to_owned()))
        );
        assert_eq!(
            ReuseDecision::decode(
                rendered
                    .replace(r#""schema":1"#, r#""schema":"1""#)
                    .as_bytes()
            ),
            Err(RecordDecodeError::UnexpectedShape {
                member: "schema".to_owned(),
                expected: "an integer",
            })
        );
    }
}
