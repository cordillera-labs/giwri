//! The durable `AdmissionDecision` of the consumer-declared (0.6) runtime.
//!
//! One record is one immutable fact: in this scope, this consumer was admitted
//! by this normalized alternative, anchored on these settled facts. It is
//! admitted in one registry transaction with the `Activation` it names, the
//! `ResolvedInputSet` that pins every input (guard proofs and proven
//! absences included), and, for a loop entry, the `LoopVisit` it mints
//! (`docs/conditional-admission-record-freeze.md` §§3–4).
//!
//! This is schema 2 of the family. Schema 1 was a staged codec that no
//! runtime ever wrote, since removed; it could not state a same-producer
//! outcome-set alternative, the Activation, or the input set, so the runtime
//! writes and reads only this layout.

use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, member, parsed, record_identity,
};
use giwri_domain::{CanonicalJson, DigestDomain, Disposition, RecordId, RecordKind};
use giwri_grammar::Name;
use giwri_ritual::AdmissionCondition;
use std::collections::BTreeSet;

/// Why the scheduler evaluated this admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AdmissionKind {
    /// A non-entry consumer's `when` (or its implicit inputs alternative).
    When,
    /// A loop entry's first visit in its parent visit.
    FirstVisit,
    /// A loop entry's next visit, by an `again` alternative of the previous.
    Again,
    /// One mapped member, admitted because its expansion recorded it.
    Member,
}

impl AdmissionKind {
    /// The recorded spelling.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::When => "when",
            Self::FirstVisit => "first_visit",
            Self::Again => "again",
            Self::Member => "member",
        }
    }

    fn of_keyword(text: &str) -> Option<Self> {
        match text {
            "when" => Some(Self::When),
            "first_visit" => Some(Self::FirstVisit),
            "again" => Some(Self::Again),
            "member" => Some(Self::Member),
            _ => None,
        }
    }
}

/// One normalized condition of the matched alternative, in the subset the
/// runtime evaluates. Value, detail and attempt conditions are refused before
/// a Ritual runs, so they have no recorded form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AdmittedCondition {
    /// The resolved producer's outcome set meets `any_of`.
    Outcome {
        producer: Name,
        any_of: BTreeSet<Name>,
    },
    /// The producer settled with this disposition.
    Disposition {
        producer: Name,
        disposition: Disposition,
    },
    /// The named loop recorded an exhaustion.
    Exhausted(Name),
    /// A value, detail or attempt test on the producer's settled result,
    /// as the topology records it (`producer` and `test`), held as its
    /// canonical bytes.
    Observed(String),
}

impl AdmittedCondition {
    /// The recordable form of a validated condition, or `None` for a test
    /// on a value fixed before any producer ran, which validation refuses.
    ///
    /// # Panics
    ///
    /// Never: canonical JSON bytes are UTF-8.
    #[must_use]
    pub fn of(condition: &AdmissionCondition) -> Option<Self> {
        match condition {
            AdmissionCondition::Outcome { producer, any_of } => Some(Self::Outcome {
                producer: producer.clone(),
                any_of: any_of.clone(),
            }),
            AdmissionCondition::Disposition {
                producer,
                disposition,
                detail: None,
                attempt: None,
            } => Some(Self::Disposition {
                producer: producer.clone(),
                disposition: *disposition,
            }),
            AdmissionCondition::Exhausted(entry) => Some(Self::Exhausted(entry.clone())),
            AdmissionCondition::Disposition { .. } | AdmissionCondition::Value { .. } => {
                giwri_ritual::condition_record(condition).map(|record| {
                    Self::Observed(
                        String::from_utf8(record.to_canonical_bytes())
                            .expect("canonical JSON is UTF-8"),
                    )
                })
            }
        }
    }

    fn value(&self) -> CanonicalJson {
        match self {
            Self::Outcome { producer, any_of } => CanonicalJson::object_of_distinct_members(vec![
                member(
                    "any_of",
                    CanonicalJson::array(
                        any_of
                            .iter()
                            .map(|label| CanonicalJson::string(label.as_str())),
                    ),
                ),
                member("kind", CanonicalJson::string("outcome")),
                member("producer", CanonicalJson::string(producer.as_str())),
            ]),
            Self::Disposition {
                producer,
                disposition,
            } => CanonicalJson::object_of_distinct_members(vec![
                member("disposition", CanonicalJson::string(disposition.key())),
                member("kind", CanonicalJson::string("disposition")),
                member("producer", CanonicalJson::string(producer.as_str())),
            ]),
            Self::Exhausted(entry) => CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("exhausted")),
                member("loop", CanonicalJson::string(entry.as_str())),
            ]),
            Self::Observed(test) => CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("observed")),
                member(
                    "test",
                    CanonicalJson::parse(test.as_bytes())
                        .expect("an observed test holds canonical JSON"),
                ),
            ]),
        }
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let name = |member: &str| reader.named(member, |text| Name::new(text).ok());
        match reader.text("kind")? {
            "outcome" => {
                let labels = reader
                    .array("any_of")?
                    .iter()
                    .map(|value| {
                        value
                            .text()
                            .and_then(|text| Name::new(text).ok())
                            .ok_or_else(|| BodyReader::wrong_shape("any_of", "outcome names"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if labels.is_empty() || labels.windows(2).any(|pair| pair[0] >= pair[1]) {
                    return Err(BodyReader::wrong_shape(
                        "any_of",
                        "a non-empty strictly sorted set of outcome names",
                    ));
                }
                Ok(Self::Outcome {
                    producer: name("producer")?,
                    any_of: labels.into_iter().collect(),
                })
            }
            "disposition" => Ok(Self::Disposition {
                producer: name("producer")?,
                disposition: reader.named("disposition", Disposition::from_key)?,
            }),
            "exhausted" => Ok(Self::Exhausted(name("loop")?)),
            "observed" => Ok(Self::Observed(
                String::from_utf8(reader.required_member("test")?.to_canonical_bytes())
                    .expect("canonical JSON is UTF-8"),
            )),
            other => Err(RecordDecodeError::UnreadableValue {
                member: "kind".to_owned(),
                value: other.to_owned(),
            }),
        }
    }
}

/// The settled fact one condition was evaluated on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AdmittedEvidence {
    fact: RecordId,
    fate: Option<RecordId>,
    /// The governing `WakingResult`, for a detail or attempt test read from it.
    waking_result: Option<RecordId>,
}

impl AdmittedEvidence {
    /// A Summon occurrence and the terminal fact that settled it.
    ///
    /// # Errors
    ///
    /// Refuses a fact that is not an `Activation`, or a fate that is not its
    /// `ActivationResolution`, `TerminalDisposition`, or — for a resolved
    /// boundary Capture — its `Capture` observation.
    pub fn settled(activation: RecordId, fate: RecordId) -> Result<Self, RecordDecodeError> {
        let evidence = Self {
            fact: activation,
            fate: Some(fate),
            waking_result: None,
        };
        evidence.validate()?;
        Ok(evidence)
    }

    /// The same, naming the governing `WakingResult` a detail or attempt
    /// test was read from.
    ///
    /// # Errors
    ///
    /// As [`Self::settled`], and refuses a result of another family.
    pub fn observed(
        activation: RecordId,
        fate: RecordId,
        waking_result: RecordId,
    ) -> Result<Self, RecordDecodeError> {
        let evidence = Self {
            fact: activation,
            fate: Some(fate),
            waking_result: Some(waking_result),
        };
        evidence.validate()?;
        Ok(evidence)
    }

    /// A fact that exists only by having settled: an `Exhaustion`, a cohort
    /// result, an expansion site's own result, or a Gather's resolution.
    ///
    /// # Errors
    ///
    /// Refuses any other record family.
    pub fn recorded(fact: RecordId) -> Result<Self, RecordDecodeError> {
        let evidence = Self {
            fact,
            fate: None,
            waking_result: None,
        };
        evidence.validate()?;
        Ok(evidence)
    }

    /// The occurrence the condition read.
    #[must_use]
    pub const fn fact(&self) -> RecordId {
        self.fact
    }

    /// The terminal fact of an `Activation` occurrence.
    #[must_use]
    pub const fn fate(&self) -> Option<RecordId> {
        self.fate
    }

    /// The governing `WakingResult` a detail or attempt test read.
    #[must_use]
    pub const fn waking_result(&self) -> Option<RecordId> {
        self.waking_result
    }

    fn validate(&self) -> Result<(), RecordDecodeError> {
        if self
            .waking_result
            .is_some_and(|result| result.kind() != RecordKind::WakingResult)
        {
            return Err(BodyReader::wrong_shape(
                "evidence.waking_result",
                "a WakingResult",
            ));
        }
        match (self.fact.kind(), self.fate.map(|fate| fate.kind())) {
            (
                RecordKind::Activation,
                Some(
                    RecordKind::ActivationResolution
                    | RecordKind::TerminalDisposition
                    | RecordKind::Capture,
                ),
            )
            | (
                RecordKind::Exhaustion
                | RecordKind::GroupResult
                | RecordKind::ExpansionInstance
                | RecordKind::GatherResolution,
                None,
            ) => Ok(()),
            _ => Err(BodyReader::wrong_shape(
                "evidence",
                "an Activation with its settling fate, or a fact that settles by existing",
            )),
        }
    }

    fn value(&self) -> CanonicalJson {
        let mut members = vec![member("fact", CanonicalJson::string(self.fact.to_string()))];
        if let Some(fate) = self.fate {
            members.push(member("fate", CanonicalJson::string(fate.to_string())));
        }
        if let Some(result) = self.waking_result {
            members.push(member(
                "waking_result",
                CanonicalJson::string(result.to_string()),
            ));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let reference = |text: &str| text.parse::<RecordId>().ok();
        let optional = |name: &str| {
            reader
                .optional_text(name)?
                .map(|text| {
                    reference(text).ok_or_else(|| RecordDecodeError::UnreadableValue {
                        member: name.to_owned(),
                        value: text.to_owned(),
                    })
                })
                .transpose()
        };
        let evidence = Self {
            fact: reader.named("fact", reference)?,
            fate: optional("fate")?,
            waking_result: optional("waking_result")?,
        };
        evidence.validate()?;
        Ok(evidence)
    }
}

/// The causal key of one admission, without its writer: the stable scope
/// continuation of the lineage, the consumer, the visit path of its scope
/// (a loop entry's parent path), and its unordered anchor facts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AdmissionRecordKey {
    scope_continuation: RecordId,
    consumer: Name,
    scope_path: Vec<RecordId>,
    anchors: Vec<RecordId>,
}

impl AdmissionRecordKey {
    /// Build a key, keeping the path order and sorting the anchors.
    ///
    /// # Errors
    ///
    /// Refuses a scope continuation of another family, a path member that is
    /// not a distinct `LoopVisit`, or a repeated anchor.
    pub fn new(
        scope_continuation: RecordId,
        consumer: Name,
        scope_path: Vec<RecordId>,
        mut anchors: Vec<RecordId>,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(
            scope_continuation,
            RecordKind::ExecutionContinuation,
            "key.scope_continuation",
        )?;
        let mut seen = std::collections::HashSet::new();
        for visit in &scope_path {
            validate_record_kind(*visit, RecordKind::LoopVisit, "key.scope_path")?;
            if !seen.insert(*visit) {
                return Err(BodyReader::wrong_shape(
                    "key.scope_path",
                    "distinct LoopVisit identities",
                ));
            }
        }
        anchors.sort_by_key(ToString::to_string);
        if anchors.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(BodyReader::wrong_shape(
                "key.anchors",
                "distinct anchor fact identities",
            ));
        }
        Ok(Self {
            scope_continuation,
            consumer,
            scope_path,
            anchors,
        })
    }

    /// The first continuation of the lineage, retained across resume.
    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    /// The admitted consumer.
    #[must_use]
    pub const fn consumer(&self) -> &Name {
        &self.consumer
    }

    /// The enclosing visit path, outermost first; empty at the root.
    #[must_use]
    pub fn scope_path(&self) -> &[RecordId] {
        &self.scope_path
    }

    /// The settled anchor facts, in canonical order.
    #[must_use]
    pub fn anchors(&self) -> &[RecordId] {
        &self.anchors
    }

    pub(crate) fn value(&self) -> CanonicalJson {
        let ids = |ids: &[RecordId]| {
            CanonicalJson::array(ids.iter().map(|id| CanonicalJson::string(id.to_string())))
        };
        CanonicalJson::object_of_distinct_members(vec![
            member("anchors", ids(&self.anchors)),
            member("consumer", CanonicalJson::string(self.consumer.as_str())),
            member(
                "scope_continuation",
                CanonicalJson::string(self.scope_continuation.to_string()),
            ),
            member("scope_path", ids(&self.scope_path)),
        ])
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let ids = |member: &str| {
            reader
                .array(member)?
                .iter()
                .map(|value| {
                    value
                        .text()
                        .and_then(|text| text.parse::<RecordId>().ok())
                        .ok_or_else(|| BodyReader::wrong_shape("key", "record identities"))
                })
                .collect::<Result<Vec<_>, _>>()
        };
        let anchors = ids("anchors")?;
        let scope_path = ids("scope_path")?;
        let key = Self::new(
            typed_reference(
                reader,
                "scope_continuation",
                RecordKind::ExecutionContinuation,
            )?,
            reader.named("consumer", |text| Name::new(text).ok())?,
            scope_path,
            anchors.clone(),
        )?;
        if key.anchors != anchors {
            return Err(BodyReader::wrong_shape(
                "key.anchors",
                "anchors in canonical order",
            ));
        }
        Ok(key)
    }
}

/// One admitted consumer occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionRecord {
    id: RecordId,
    owner: RecordId,
    key: AdmissionRecordKey,
    kind: AdmissionKind,
    alternative: Vec<AdmittedCondition>,
    evidence: Vec<AdmittedEvidence>,
    activation: RecordId,
    resolved_inputs: RecordId,
    visit: Option<RecordId>,
}

/// The parts of a new admission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionParts {
    /// The continuation writing the decision.
    pub owner: RecordId,
    /// Its causal key.
    pub key: AdmissionRecordKey,
    /// Why it was evaluated.
    pub kind: AdmissionKind,
    /// The matched alternative's normalized conditions.
    pub alternative: Vec<AdmittedCondition>,
    /// The fact each condition was evaluated on, aligned with `alternative`.
    pub evidence: Vec<AdmittedEvidence>,
    /// The Activation it admits.
    pub activation: RecordId,
    /// The input set that Activation runs against.
    pub resolved_inputs: RecordId,
    /// The `LoopVisit` a loop entry's admission mints.
    pub visit: Option<RecordId>,
}

impl AdmissionRecord {
    /// This family's body schema for the consumer-declared runtime.
    pub const SCHEMA: i32 = 2;
    /// Content identity domain of the family.
    pub const DOMAIN: DigestDomain = DigestDomain::AdmissionDecision;

    /// A new decision.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families, evidence that does not align
    /// with the alternative, or a minted visit on a `when` admission (or none
    /// on a loop entry's).
    pub fn new(id: RecordId, parts: AdmissionParts) -> Result<Self, RecordDecodeError> {
        let record = Self {
            id,
            owner: parts.owner,
            key: parts.key,
            kind: parts.kind,
            alternative: parts.alternative,
            evidence: parts.evidence,
            activation: parts.activation,
            resolved_inputs: parts.resolved_inputs,
            visit: parts.visit,
        };
        record.validate()?;
        Ok(record)
    }

    fn validate(&self) -> Result<(), RecordDecodeError> {
        validate_record_kind(self.id, RecordKind::AdmissionDecision, "id")?;
        validate_record_kind(self.owner, RecordKind::ExecutionContinuation, "owner")?;
        validate_record_kind(self.activation, RecordKind::Activation, "activation")?;
        validate_record_kind(
            self.resolved_inputs,
            RecordKind::ResolvedInputSet,
            "resolved_inputs",
        )?;
        if self.alternative.len() != self.evidence.len() {
            return Err(BodyReader::wrong_shape(
                "evidence",
                "one evaluated fact per condition of the alternative",
            ));
        }
        if self.kind == AdmissionKind::Member
            && !(self.alternative.is_empty()
                && matches!(self.key.anchors(), [one] if one.kind() == RecordKind::MappedOccurrence))
        {
            return Err(BodyReader::wrong_shape(
                "key.anchors",
                "a member's own MappedOccurrence and no condition",
            ));
        }
        match (self.kind, self.visit) {
            (AdmissionKind::When | AdmissionKind::Member, None) => Ok(()),
            (AdmissionKind::FirstVisit | AdmissionKind::Again, Some(visit)) => {
                validate_record_kind(visit, RecordKind::LoopVisit, "visit")
            }
            _ => Err(BodyReader::wrong_shape(
                "visit",
                "a minted LoopVisit exactly when a loop entry is admitted",
            )),
        }
    }

    /// The record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that wrote the decision, which places it in a lineage.
    #[must_use]
    pub const fn owner(&self) -> RecordId {
        self.owner
    }

    /// Its causal key.
    #[must_use]
    pub const fn key(&self) -> &AdmissionRecordKey {
        &self.key
    }

    /// Why it was evaluated.
    #[must_use]
    pub const fn kind(&self) -> AdmissionKind {
        self.kind
    }

    /// The matched alternative.
    #[must_use]
    pub fn alternative(&self) -> &[AdmittedCondition] {
        &self.alternative
    }

    /// The fact each condition read.
    #[must_use]
    pub fn evidence(&self) -> &[AdmittedEvidence] {
        &self.evidence
    }

    /// The admitted Activation.
    #[must_use]
    pub const fn activation(&self) -> RecordId {
        self.activation
    }

    /// The input set it runs against.
    #[must_use]
    pub const fn resolved_inputs(&self) -> RecordId {
        self.resolved_inputs
    }

    /// The minted `LoopVisit` of a loop entry's admission.
    #[must_use]
    pub const fn visit(&self) -> Option<RecordId> {
        self.visit
    }

    /// Whether `other` makes the same semantic claim: the same key and the
    /// same matched alternative over the same evidence. The writer, the
    /// record identity, and the identities it minted are not compared; two
    /// writers of one key with different claims are a divergent claim.
    #[must_use]
    pub fn same_semantic_body_as(&self, other: &Self) -> bool {
        self.key == other.key
            && self.kind == other.kind
            && self.alternative == other.alternative
            && self.evidence == other.evidence
    }

    /// The canonical body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "activation",
                CanonicalJson::string(self.activation.to_string()),
            ),
            member(
                "alternative",
                CanonicalJson::array(self.alternative.iter().map(AdmittedCondition::value)),
            ),
            member(
                "evidence",
                CanonicalJson::array(self.evidence.iter().map(AdmittedEvidence::value)),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("key", self.key.value()),
            member("kind", CanonicalJson::string(self.kind.keyword())),
            member("owner", CanonicalJson::string(self.owner.to_string())),
            member(
                "resolved_inputs",
                CanonicalJson::string(self.resolved_inputs.to_string()),
            ),
        ];
        if let Some(visit) = self.visit {
            members.push(member("visit", CanonicalJson::string(visit.to_string())));
        }
        body_with_schema(Self::SCHEMA, members)
    }

    /// Decode one canonical schema-2 body.
    ///
    /// # Errors
    ///
    /// Refuses another schema, unknown or missing members, wrong families,
    /// misaligned evidence, and non-canonical bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&body, Self::SCHEMA, |reader| {
            let items = |member: &str| reader.array(member);
            let alternative = items("alternative")?
                .iter()
                .map(|value| BodyReader::item("alternative", value, AdmittedCondition::decode))
                .collect::<Result<Vec<_>, _>>()?;
            let evidence = items("evidence")?
                .iter()
                .map(|value| BodyReader::item("evidence", value, AdmittedEvidence::decode))
                .collect::<Result<Vec<_>, _>>()?;
            let kind = reader.named("kind", AdmissionKind::of_keyword)?;
            let visit = reader
                .optional_text("visit")?
                .map(|text| {
                    text.parse::<RecordId>()
                        .map_err(|_| RecordDecodeError::UnreadableValue {
                            member: "visit".to_owned(),
                            value: text.to_owned(),
                        })
                })
                .transpose()?;
            Self::new(
                record_identity(reader, RecordKind::AdmissionDecision)?,
                AdmissionParts {
                    owner: typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                    key: reader.object("key", AdmissionRecordKey::decode)?,
                    kind,
                    alternative,
                    evidence,
                    activation: typed_reference(reader, "activation", RecordKind::Activation)?,
                    resolved_inputs: typed_reference(
                        reader,
                        "resolved_inputs",
                        RecordKind::ResolvedInputSet,
                    )?,
                    visit,
                },
            )
        })?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "body",
                "canonical AdmissionDecision schema-2 bytes",
            ));
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::{AttemptTest, ValueComparison};

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn parts(kind: AdmissionKind, visit: Option<RecordId>) -> AdmissionParts {
        let classifier = id(RecordKind::Activation);
        let exhaustion = id(RecordKind::Exhaustion);
        AdmissionParts {
            owner: id(RecordKind::ExecutionContinuation),
            key: AdmissionRecordKey::new(
                id(RecordKind::ExecutionContinuation),
                name("join"),
                vec![id(RecordKind::LoopVisit)],
                vec![exhaustion, classifier],
            )
            .unwrap(),
            kind,
            alternative: vec![
                AdmittedCondition::Outcome {
                    producer: name("classify"),
                    any_of: BTreeSet::from([name("api"), name("auth")]),
                },
                AdmittedCondition::Disposition {
                    producer: name("classify"),
                    disposition: Disposition::Resolved,
                },
                AdmittedCondition::Exhausted(name("review")),
                AdmittedCondition::of(&AdmissionCondition::Disposition {
                    producer: name("classify"),
                    disposition: Disposition::ExecutionFailed,
                    detail: None,
                    attempt: Some(AttemptTest::TimedOut),
                })
                .unwrap(),
            ],
            evidence: vec![
                AdmittedEvidence::settled(classifier, id(RecordKind::ActivationResolution))
                    .unwrap(),
                AdmittedEvidence::settled(classifier, id(RecordKind::TerminalDisposition)).unwrap(),
                AdmittedEvidence::recorded(exhaustion).unwrap(),
                AdmittedEvidence::observed(
                    classifier,
                    id(RecordKind::TerminalDisposition),
                    id(RecordKind::WakingResult),
                )
                .unwrap(),
            ],
            activation: id(RecordKind::Activation),
            resolved_inputs: id(RecordKind::ResolvedInputSet),
            visit,
        }
    }

    #[test]
    fn a_member_is_admitted_by_its_own_occurrence_and_no_condition() {
        let member = |anchors: Vec<RecordId>| {
            let mut parts = parts(AdmissionKind::Member, None);
            parts.key = AdmissionRecordKey::new(
                parts.key.scope_continuation(),
                name("review"),
                Vec::new(),
                anchors,
            )
            .unwrap();
            parts.alternative.clear();
            parts.evidence.clear();
            parts
        };
        let decision = || id(RecordKind::AdmissionDecision);
        let occurrence = id(RecordKind::MappedOccurrence);
        let record = AdmissionRecord::new(decision(), member(vec![occurrence])).unwrap();
        assert_eq!(
            AdmissionRecord::decode(&record.to_canonical_bytes()).unwrap(),
            record
        );
        assert_eq!(record.kind(), AdmissionKind::Member);
        for anchors in [
            Vec::new(),
            vec![id(RecordKind::ExpansionInstance)],
            vec![occurrence, id(RecordKind::MappedOccurrence)],
        ] {
            assert!(AdmissionRecord::new(decision(), member(anchors)).is_err());
        }
        let conditioned = parts(AdmissionKind::Member, None);
        assert!(AdmissionRecord::new(decision(), conditioned).is_err());
        let mut visiting = member(vec![occurrence]);
        visiting.visit = Some(id(RecordKind::LoopVisit));
        assert!(AdmissionRecord::new(decision(), visiting).is_err());
        for fact in [RecordKind::ExpansionInstance, RecordKind::GatherResolution] {
            assert!(AdmittedEvidence::recorded(id(fact)).is_ok(), "{fact}");
        }
    }

    #[test]
    fn a_decision_round_trips_with_its_key_alternative_and_references() {
        for (kind, visit) in [
            (AdmissionKind::When, None),
            (AdmissionKind::FirstVisit, Some(id(RecordKind::LoopVisit))),
            (AdmissionKind::Again, Some(id(RecordKind::LoopVisit))),
        ] {
            let parts = parts(kind, visit);
            let record =
                AdmissionRecord::new(id(RecordKind::AdmissionDecision), parts.clone()).unwrap();
            let decoded = AdmissionRecord::decode(&record.to_canonical_bytes()).unwrap();
            assert_eq!(decoded, record);
            assert_eq!(decoded.kind(), kind);
            assert_eq!(decoded.visit(), visit);
            assert_eq!(decoded.owner(), parts.owner);
            assert_eq!(decoded.activation(), parts.activation);
            assert_eq!(decoded.resolved_inputs(), parts.resolved_inputs);
            assert_eq!(decoded.alternative(), parts.alternative.as_slice());
            assert_eq!(decoded.evidence(), parts.evidence.as_slice());
            assert_eq!(decoded.key().consumer(), &name("join"));
            assert_eq!(decoded.key().scope_path().len(), 1);
            assert_eq!(decoded.key().anchors().len(), 2);
            assert_eq!(
                decoded.key().scope_continuation(),
                parts.key.scope_continuation()
            );
            assert!(decoded.evidence()[2].fate().is_none());
            assert_eq!(decoded.evidence()[0].fact(), decoded.evidence()[1].fact());
            assert_eq!(AdmissionRecord::DOMAIN, DigestDomain::AdmissionDecision);
            assert_eq!(kind, AdmissionKind::of_keyword(kind.keyword()).unwrap());
        }
        assert_eq!(AdmissionKind::of_keyword("other"), None);
    }

    #[test]
    fn the_semantic_body_ignores_the_writer_and_minted_identities_only() {
        let parts = parts(AdmissionKind::When, None);
        let first = AdmissionRecord::new(id(RecordKind::AdmissionDecision), parts.clone()).unwrap();
        let mut rewritten = parts.clone();
        rewritten.owner = id(RecordKind::ExecutionContinuation);
        rewritten.activation = id(RecordKind::Activation);
        rewritten.resolved_inputs = id(RecordKind::ResolvedInputSet);
        let second = AdmissionRecord::new(id(RecordKind::AdmissionDecision), rewritten).unwrap();
        assert!(first.same_semantic_body_as(&second));
        let mut diverging = parts;
        diverging.alternative.pop();
        diverging.evidence.pop();
        let third = AdmissionRecord::new(id(RecordKind::AdmissionDecision), diverging).unwrap();
        assert!(!first.same_semantic_body_as(&third));
    }

    #[test]
    fn malformed_decisions_are_refused_before_and_after_encoding() {
        let mut misaligned = parts(AdmissionKind::When, None);
        misaligned.evidence.pop();
        assert!(AdmissionRecord::new(id(RecordKind::AdmissionDecision), misaligned).is_err());
        assert!(
            AdmissionRecord::new(
                id(RecordKind::AdmissionDecision),
                parts(AdmissionKind::When, Some(id(RecordKind::LoopVisit)))
            )
            .is_err()
        );
        assert!(
            AdmissionRecord::new(
                id(RecordKind::AdmissionDecision),
                parts(AdmissionKind::Again, None)
            )
            .is_err()
        );
        assert!(
            AdmissionRecord::new(id(RecordKind::Activation), parts(AdmissionKind::When, None))
                .is_err()
        );
        assert!(
            AdmittedEvidence::settled(id(RecordKind::Waking), id(RecordKind::ActivationResolution))
                .is_err()
        );
        assert!(AdmittedEvidence::recorded(id(RecordKind::Activation)).is_err());
        let scope = id(RecordKind::ExecutionContinuation);
        let visit = id(RecordKind::LoopVisit);
        let fact = id(RecordKind::Activation);
        assert!(
            AdmissionRecordKey::new(id(RecordKind::Activation), name("x"), vec![], vec![]).is_err()
        );
        assert!(AdmissionRecordKey::new(scope, name("x"), vec![visit, visit], vec![]).is_err());
        assert!(AdmissionRecordKey::new(scope, name("x"), vec![fact], vec![]).is_err());
        assert!(AdmissionRecordKey::new(scope, name("x"), vec![], vec![fact, fact]).is_err());

        let record = AdmissionRecord::new(
            id(RecordKind::AdmissionDecision),
            parts(AdmissionKind::FirstVisit, Some(visit)),
        )
        .unwrap();
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        for (from, to) in [
            ("\"kind\":\"first_visit\"", "\"kind\":\"later\""),
            ("\"schema\":2", "\"schema\":1"),
            ("\"kind\":\"outcome\"", "\"kind\":\"value\""),
            ("[\"api\",\"auth\"]", "[\"auth\",\"api\"]"),
            ("[\"api\",\"auth\"]", "[]"),
            ("[\"api\",\"auth\"]", "[3]"),
            ("\"disposition\":\"resolved\"", "\"disposition\":\"done\""),
        ] {
            let changed = text.replace(from, to);
            assert_ne!(changed, text, "{from}");
            assert!(
                AdmissionRecord::decode(changed.as_bytes()).is_err(),
                "{from}"
            );
        }
        let anchors = record.key().anchors();
        let swapped = text.replacen(
            &format!("[\"{}\",\"{}\"]", anchors[0], anchors[1]),
            &format!("[\"{}\",\"{}\"]", anchors[1], anchors[0]),
            1,
        );
        assert_ne!(swapped, text);
        assert!(AdmissionRecord::decode(swapped.as_bytes()).is_err());
        let bad_path = text.replace(&visit.to_string(), "not-an-id");
        assert!(AdmissionRecord::decode(bad_path.as_bytes()).is_err());
        let bad_fate = text.replace(
            &record.evidence()[0].fate().unwrap().to_string(),
            "not-an-id",
        );
        assert!(AdmissionRecord::decode(bad_fate.as_bytes()).is_err());
        let fact = record.evidence()[0].fact();
        let governing = record.evidence()[3].waking_result().unwrap();
        for (from, to) in [
            (
                format!("\"fact\":\"{fact}\""),
                "\"fact\":\"not-an-id\"".to_owned(),
            ),
            (
                format!("\"waking_result\":\"{governing}\""),
                "\"waking_result\":3".to_owned(),
            ),
            (
                format!("\"waking_result\":\"{governing}\""),
                "\"waking_result\":\"not-an-id\"".to_owned(),
            ),
            ("\"test\":".to_owned(), "\"tests\":".to_owned()),
        ] {
            let changed = text.replacen(&from, &to, 1);
            assert_ne!(changed, text, "{from}");
            assert!(
                AdmissionRecord::decode(changed.as_bytes()).is_err(),
                "{from}"
            );
        }
        let spaced = text.replacen(':', ": ", 1);
        assert!(AdmissionRecord::decode(spaced.as_bytes()).is_err());
    }

    #[test]
    fn typed_references_and_the_key_are_checked_when_built_and_decoded() {
        let mut wrong_inputs = parts(AdmissionKind::When, None);
        wrong_inputs.resolved_inputs = id(RecordKind::Activation);
        assert!(AdmissionRecord::new(id(RecordKind::AdmissionDecision), wrong_inputs).is_err());
        let visit = id(RecordKind::LoopVisit);
        let record = AdmissionRecord::new(
            id(RecordKind::AdmissionDecision),
            parts(AdmissionKind::FirstVisit, Some(visit)),
        )
        .unwrap();
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let foreign = id(RecordKind::Activation).to_string();
        let path = record.key().scope_path()[0];
        for (from, to) in [
            (record.resolved_inputs().to_string(), foreign.clone()),
            (
                record.key().scope_continuation().to_string(),
                foreign.clone(),
            ),
            (
                format!("\"scope_path\":[\"{path}\"]"),
                format!("\"scope_path\":[\"{path}\",\"{path}\"]"),
            ),
            (
                format!("\"scope_path\":[\"{path}\"]"),
                "\"scope_path\":[7]".to_owned(),
            ),
        ] {
            let changed = text.replacen(&from, &to, 1);
            assert_ne!(changed, text, "{from}");
            assert!(
                AdmissionRecord::decode(changed.as_bytes()).is_err(),
                "{from}"
            );
        }
    }

    #[test]
    fn every_condition_on_a_producer_has_a_recorded_form() {
        let producer = name("gate");
        assert_eq!(
            AdmittedCondition::of(&AdmissionCondition::Exhausted(producer.clone())),
            Some(AdmittedCondition::Exhausted(producer.clone()))
        );
        let recorded = AdmittedCondition::of(&AdmissionCondition::Disposition {
            producer: producer.clone(),
            disposition: Disposition::ExecutionFailed,
            detail: None,
            attempt: Some(AttemptTest::TimedOut),
        });
        assert!(
            matches!(&recorded, Some(AdmittedCondition::Observed(test))
                if test.contains("\"producer\":\"gate\"") && test.contains("attempt")),
            "an attempt test is recorded as observed: {recorded:?}"
        );
        assert!(
            AdmittedEvidence::observed(
                id(RecordKind::Activation),
                id(RecordKind::TerminalDisposition),
                id(RecordKind::Waking),
            )
            .is_err(),
            "the governing result must be a WakingResult"
        );
        assert!(
            AdmittedCondition::of(&AdmissionCondition::Value {
                path: giwri_grammar::AdmissionValuePath {
                    source: giwri_grammar::AdmissionValueSource::Invocation(producer.clone()),
                    fields: Vec::new(),
                },
                comparison: ValueComparison::Lt(1),
            })
            .is_none()
        );
        assert_eq!(
            AdmittedCondition::of(&AdmissionCondition::Outcome {
                producer: producer.clone(),
                any_of: BTreeSet::from([name("pass")]),
            }),
            Some(AdmittedCondition::Outcome {
                producer: producer.clone(),
                any_of: BTreeSet::from([name("pass")]),
            })
        );
        assert_eq!(
            AdmittedCondition::of(&AdmissionCondition::Disposition {
                producer: producer.clone(),
                disposition: Disposition::Resolved,
                detail: None,
                attempt: None,
            }),
            Some(AdmittedCondition::Disposition {
                producer,
                disposition: Disposition::Resolved,
            })
        );
    }
}
