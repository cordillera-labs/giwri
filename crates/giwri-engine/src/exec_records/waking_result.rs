use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, decode_timestamp, member, parsed, record_identity,
    timestamp_value,
};
use crate::secret_resolution::SecretDeliveryProvenance;
use crate::slot_observation::{SlotCandidate, SlotFailure, SlotObservation};
use crate::terminal::{
    AttemptOutcome, DetailCode, DispositionDetail, RecordedAttempt, TerminalClassification,
};
use giwri_domain::{
    ActivationId, CanonicalJson, ContentDigest, DigestDomain, ObservationDuration,
    ObservationTimestamp, RecordId, RecordKind, WakingId,
};
use giwri_grammar::{Disposition, Name};

use super::cleanup::CleanupOutcome;
use super::harvest_evidence::{EvidenceRetention, HarvestedValue};
use super::stdio::StdioFacts;
use super::unpublished_cache::UnpublishedCache;

/// A millisecond count as a canonical number.
///
/// A count too large for a JCS number to state exactly saturates rather than
/// refusing: a record that could not say how long an attempt took would be
/// worse than one stating a ceiling no real attempt reaches. The bound itself
/// belongs to the encoder, not here — a little under three hundred thousand
/// years in milliseconds.
pub(super) fn milliseconds(count: u128) -> CanonicalJson {
    CanonicalJson::saturating_integer(i128::try_from(count).unwrap_or(i128::MAX))
}

/// A millisecond count from an already-measured interval.
pub(super) fn elapsed_millis(elapsed: ObservationDuration) -> CanonicalJson {
    milliseconds(u128::from(elapsed.elapsed_ms()))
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
    unpublished_caches: Vec<UnpublishedCache>,
}

// clone-accepted: The full durable result and the condition-safe projection expose matching identity accessors; mirroring them lets callers inspect each without converting a projection back into the full record.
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
            unpublished_caches: Vec::new(),
        }
    }

    /// The same fact, stating the caches the attempt bound and did not
    /// publish.
    #[must_use]
    pub fn with_unpublished_caches(mut self, caches: Vec<UnpublishedCache>) -> Self {
        self.unpublished_caches = caches;
        self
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
    /// they read the members their own caller decides on and, by construction,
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
            let classification = TerminalClassification::decode(reader)?;
            let reason = AttemptOutcome::validate("outcome", reader.required_member("outcome")?)?;
            if let Some(reason) = reason
                && classification.detail().map(DispositionDetail::code)
                    != Some(reason.detail_code())
            {
                return Err(BodyReader::wrong_shape(
                    "outcome.reason",
                    "a reason consistent with the terminal detail code",
                ));
            }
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
            UnpublishedCache::decode_member(reader)?;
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
        let mut members = vec![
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
        ];
        members.extend(UnpublishedCache::member_of(&self.unpublished_caches));
        body(members)
    }
}

/// The closed facts a consumer's admission condition may inspect from one
/// authoritative attempt. Full-body validation runs first, so the
/// classification and attempt agree with the record's terminal detail before
/// either decides a condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakingResultConditionFacts {
    id: RecordId,
    waking: WakingId,
    activation: ActivationId,
    classification: TerminalClassification,
    attempt: RecordedAttempt,
}

// clone-accepted: Condition-safe facts deliberately mirror WakingResult identity getters while excluding candidate evidence and other state no condition reads.
impl WakingResultConditionFacts {
    /// Project condition-safe physical facts from a validated durable result.
    ///
    /// # Errors
    ///
    /// Refuses any malformed member, unknown classification, or incompatible
    /// structured pre-launch cause in the complete record body.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        WakingResult::validate_body(bytes)?;
        let body = parsed(bytes)?;
        BodyReader::of_record_projection(&body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::WakingResult)?,
                waking: reader.named("waking", |id| id.parse().ok())?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                classification: TerminalClassification::decode(reader)?,
                attempt: RecordedAttempt::decode(reader.required_member("outcome")?)?,
            })
        })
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

    #[must_use]
    pub const fn attempt(&self) -> RecordedAttempt {
        self.attempt
    }

    /// The process's exit code, when it exited.
    #[must_use]
    pub const fn exit_code(&self) -> Option<i32> {
        self.attempt.exit_code()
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
/// not admit on evidence, so it does not read it.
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
/// stops there, deliberately: the frontier admits on no evidence, so it reads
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
    attempt: RecordedAttempt,
    elapsed_ms: u64,
    observed_at: ObservationTimestamp,
    candidates: Vec<RecordedSlot>,
    stdio: StdioFacts,
    cleanup: CleanupOutcome,
    secrets: crate::secret_resolution::RecordedSecretDelivery,
    unpublished_caches: Vec<UnpublishedCache>,
    retention: EvidenceRetention,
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
                    // police; this projection decides on the code alone, and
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
                attempt: RecordedAttempt::decode(reader.required_member("outcome")?)?,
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
                unpublished_caches: UnpublishedCache::decode_member(reader)?,
                retention: reader.named("retention", EvidenceRetention::of_keyword)?,
            })
        })
    }

    /// Whether this attempt kept what a stream no slot claimed had said. An
    /// attempt that resolved never does; for one that did, a diagnostic
    /// stream with nothing kept said nothing.
    #[must_use]
    pub const fn retains_diagnostics(&self) -> bool {
        !matches!(self.disposition, Disposition::Resolved)
            && self.retention.retains(self.disposition)
    }

    /// The durable identity of the record this evidence came from.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The process's exit code, when it exited.
    #[must_use]
    pub const fn exit_code(&self) -> Option<i32> {
        self.attempt.exit_code()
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

    /// When this terminal attempt fact was observed.
    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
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

    /// The caches the attempt bound and did not publish, in declaration order.
    #[must_use]
    pub fn unpublished_caches(&self) -> &[UnpublishedCache] {
        &self.unpublished_caches
    }
}
