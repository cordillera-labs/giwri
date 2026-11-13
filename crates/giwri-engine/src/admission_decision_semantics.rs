//! Record-independent, staged semantics for a future `AdmissionDecision`.
//!
//! This module deliberately does not encode, admit, register, or evaluate
//! durable decisions. It validates only local key/evidence shape. Cross-record
//! truth, pinned consumer definitions, and lineage membership belong to the
//! future transaction and recovery verifier.

use crate::record_encoding::typed_references::typed_reference;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, member, parsed, record_identity,
};
use giwri_domain::{CanonicalJson, DetailCode, DigestDomain, EvidenceShape, RecordId, RecordKind};
use giwri_grammar::{
    AdmissionAtom, AdmissionValuePath, AdmissionValueSource, IterationField, Name, RouteAttempt,
    RouteComparison, RouteDetail, RouteDetailEvidence, SlotRef,
};
use std::fmt;

/// A consumer admission lookup key, excluding the continuation that writes
/// the eventual decision. The scope continuation is supplied per scope: root
/// scope uses the `GraphInstance` root continuation; visit scope uses its
/// `LoopVisit` scope continuation. Anchor identities are type-checked only as
/// canonical, unique record IDs here; the cross-record verifier must establish
/// that each anchor family and identity is allowed by the pinned consumer
/// definition and belongs to the selected scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionDecisionKey {
    scope_continuation: RecordId,
    consumer: Name,
    scope_path: Vec<RecordId>,
    anchors: Vec<RecordId>,
}

impl AdmissionDecisionKey {
    /// Build a canonical key while preserving the ordered scope path.
    ///
    /// # Errors
    ///
    /// Refuses a non-continuation scope key, non-visit path member, repeated
    /// scope-path identity, or repeated anchor identity.
    pub fn new(
        scope_continuation: RecordId,
        consumer: Name,
        scope_path: Vec<RecordId>,
        mut anchors: Vec<RecordId>,
    ) -> Result<Self, AdmissionSemanticsError> {
        require_kind(scope_continuation, RecordKind::ExecutionContinuation)?;
        for visit in &scope_path {
            require_kind(*visit, RecordKind::LoopVisit)?;
        }
        if has_duplicates(&scope_path) {
            return Err(AdmissionSemanticsError::DuplicateScopePath);
        }
        if has_duplicates(&anchors) {
            return Err(AdmissionSemanticsError::DuplicateAnchor);
        }
        anchors.sort_by_key(ToString::to_string);
        Ok(Self {
            scope_continuation,
            consumer,
            scope_path,
            anchors,
        })
    }

    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    #[must_use]
    pub fn consumer(&self) -> &Name {
        &self.consumer
    }

    #[must_use]
    pub fn scope_path(&self) -> &[RecordId] {
        &self.scope_path
    }

    /// Anchor fact identities in canonical order; duplicates are rejected.
    #[must_use]
    pub fn anchors(&self) -> &[RecordId] {
        &self.anchors
    }
}

/// Evidence variants whose source identity is currently expressible with
/// existing typed records. Expansion occurrence evidence is explicitly
/// unavailable until its body and digest contract are wired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueEvidence {
    InvocationArgument {
        values: RecordId,
        argument: Name,
    },
    ProjectCapture {
        graph: RecordId,
        capture: RecordId,
    },
    Slot {
        activation: RecordId,
        resolution: RecordId,
        slot: Name,
    },
    Disposition {
        fate: SettledFateEvidence,
    },
    State {
        visit: RecordId,
        slot: Name,
    },
    Iteration {
        visit: RecordId,
    },
    Unsupported(UnsupportedEvidence),
}

/// Predicate evidence whose source family is not ready to be safely resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedEvidence {
    ExpansionOccurrence,
    Exhaustion,
    CompositeCohortResult,
}

/// The stored source for a producer's settled disposition projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettledFateEvidence {
    Resolved {
        activation: RecordId,
        resolution: RecordId,
    },
    Terminal {
        activation: RecordId,
        disposition: RecordId,
    },
}

/// Provenance supporting one evaluated selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PredicateEvidence {
    Outcome {
        activation: RecordId,
        resolution: RecordId,
    },
    Disposition {
        fate: SettledFateEvidence,
        waking_result: Option<RecordId>,
    },
    Value(ValueEvidence),
    Unsupported(UnsupportedEvidence),
}

/// One selector and its locally checked typed source evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluatedPredicateAtom {
    selector: AdmissionAtom,
    evidence: PredicateEvidence,
}

impl EvaluatedPredicateAtom {
    /// Pair one selector with typed evidence of the corresponding family.
    ///
    /// # Errors
    ///
    /// Refuses mismatched selector/evidence variants, wrong record families,
    /// source-name mismatches, and evidence variants not yet supported.
    pub fn new(
        selector: AdmissionAtom,
        evidence: PredicateEvidence,
    ) -> Result<Self, AdmissionSemanticsError> {
        validate_evidence(&selector, &evidence)?;
        Ok(Self { selector, evidence })
    }

    #[must_use]
    pub fn selector(&self) -> &AdmissionAtom {
        &self.selector
    }

    #[must_use]
    pub fn evidence(&self) -> &PredicateEvidence {
        &self.evidence
    }
}

/// A candidate decision's semantic contents; this is not a durable record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionDecisionSemantics {
    key: AdmissionDecisionKey,
    owner_continuation: RecordId,
    matched_alternative: Vec<AdmissionAtom>,
    evaluated_atoms: Vec<EvaluatedPredicateAtom>,
}

impl AdmissionDecisionSemantics {
    /// Construct local semantics, checking alternative/evidence alignment.
    ///
    /// # Errors
    ///
    /// Refuses a non-continuation owner, different alternative/evidence
    /// lengths, or selectors that do not align positionally.
    pub fn new(
        key: AdmissionDecisionKey,
        owner_continuation: RecordId,
        matched_alternative: Vec<AdmissionAtom>,
        evaluated_atoms: Vec<EvaluatedPredicateAtom>,
    ) -> Result<Self, AdmissionSemanticsError> {
        require_kind(owner_continuation, RecordKind::ExecutionContinuation)?;
        if matched_alternative.len() != evaluated_atoms.len() {
            return Err(AdmissionSemanticsError::AlternativeEvidenceShape);
        }
        for (selector, evaluated) in matched_alternative.iter().zip(&evaluated_atoms) {
            if selector != evaluated.selector() {
                return Err(AdmissionSemanticsError::SelectorEvidenceMismatch);
            }
        }
        Ok(Self {
            key,
            owner_continuation,
            matched_alternative,
            evaluated_atoms,
        })
    }

    #[must_use]
    pub fn key(&self) -> &AdmissionDecisionKey {
        &self.key
    }

    #[must_use]
    pub const fn owner_continuation(&self) -> RecordId {
        self.owner_continuation
    }

    #[must_use]
    pub fn matched_alternative(&self) -> &[AdmissionAtom] {
        &self.matched_alternative
    }

    #[must_use]
    pub fn evaluated_atoms(&self) -> &[EvaluatedPredicateAtom] {
        &self.evaluated_atoms
    }

    /// Compare the semantic decision body while ignoring its writing owner.
    ///
    /// The owner continuation determines lineage placement, but it is not
    /// part of same-key body equality. `PartialEq` on this whole candidate
    /// still includes the owner and is therefore a stronger comparison.
    #[must_use]
    pub fn same_semantic_body_as(&self, other: &Self) -> bool {
        self.key == other.key
            && self.matched_alternative == other.matched_alternative
            && self.evaluated_atoms == other.evaluated_atoms
    }
}

/// The standalone versioned body for a staged admission decision.
///
/// This codec is deliberately not wired into admission transactions, recovery,
/// or CAS reference traversal. Its closed body currently supports only the
/// selector/evidence families that have typed local encodings below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionDecisionRecord {
    id: RecordId,
    semantics: AdmissionDecisionSemantics,
}

impl AdmissionDecisionRecord {
    /// Version of the `AdmissionDecision` family body, independent of global
    /// record schema.
    pub const SCHEMA: i32 = 1;
    /// Content identity domain for this family's canonical body.
    pub const DOMAIN: DigestDomain = DigestDomain::AdmissionDecision;

    /// Build a record only when every selector has a supported canonical
    /// encoding and satisfies the consumer grammar's local disposition rules.
    ///
    /// # Errors
    ///
    /// Refuses a non-AdmissionDecision identity or selectors outside this
    /// staged codec's explicitly supported canonical subset.
    pub fn new(
        id: RecordId,
        semantics: AdmissionDecisionSemantics,
    ) -> Result<Self, AdmissionDecisionCodecError> {
        if id.kind() != RecordKind::AdmissionDecision {
            return Err(AdmissionDecisionCodecError::WrongIdentityKind);
        }
        for atom in semantics.matched_alternative() {
            validate_encodable_atom(atom)?;
        }
        Ok(Self { id, semantics })
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    #[must_use]
    pub fn semantics(&self) -> &AdmissionDecisionSemantics {
        &self.semantics
    }

    /// Canonical closed schema-1 body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body_with_schema(
            Self::SCHEMA,
            vec![
                member(
                    "evaluated_evidence",
                    CanonicalJson::array(
                        self.semantics
                            .evaluated_atoms()
                            .iter()
                            .map(|atom| evidence_value(atom.evidence())),
                    ),
                ),
                member("id", id_value(self.id)),
                member("key", key_value(self.semantics.key())),
                member(
                    "matched_alternative",
                    CanonicalJson::array(
                        self.semantics.matched_alternative().iter().map(atom_value),
                    ),
                ),
                member(
                    "owner_continuation",
                    id_value(self.semantics.owner_continuation()),
                ),
            ],
        )
    }

    /// Decode a canonical closed schema-1 body, refusing unsupported or
    /// malformed selectors and evidence rather than skipping unknown data.
    ///
    /// # Errors
    ///
    /// Refuses malformed/noncanonical JSON, unknown schema or members,
    /// invalid record references, unsupported variants, or mismatched
    /// alternative/evidence vectors.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&body, Self::SCHEMA, |reader| {
            let id = record_identity(reader, RecordKind::AdmissionDecision)?;
            let owner = typed_reference(
                reader,
                "owner_continuation",
                RecordKind::ExecutionContinuation,
            )?;
            let key = reader.object("key", decode_key)?;
            let alternative = reader
                .array("matched_alternative")?
                .iter()
                .map(|value| BodyReader::item("matched_alternative", value, decode_atom))
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .map(|atom| {
                    validate_encodable_atom(&atom).map_err(|_| {
                        BodyReader::wrong_shape(
                            "matched_alternative",
                            "a supported selector satisfying local grammar constraints",
                        )
                    })?;
                    Ok(atom)
                })
                .collect::<Result<Vec<_>, RecordDecodeError>>()?;
            let evidence = reader
                .array("evaluated_evidence")?
                .iter()
                .map(|value| BodyReader::item("evaluated_evidence", value, decode_evidence))
                .collect::<Result<Vec<_>, _>>()?;
            if alternative.len() != evidence.len() {
                return Err(BodyReader::wrong_shape(
                    "evaluated_evidence",
                    "one evidence value per matched selector",
                ));
            }
            let evaluated = alternative
                .iter()
                .cloned()
                .zip(evidence)
                .map(|(selector, evidence)| {
                    EvaluatedPredicateAtom::new(selector, evidence).map_err(|_| {
                        BodyReader::wrong_shape(
                            "evaluated_evidence",
                            "evidence matching the selector",
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let semantics = AdmissionDecisionSemantics::new(key, owner, alternative, evaluated)
                .map_err(|_| {
                    BodyReader::wrong_shape("matched_alternative", "aligned selectors and evidence")
                })?;
            Ok(Self { id, semantics })
        })?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "body",
                "canonical AdmissionDecision schema-1 bytes",
            ));
        }
        Ok(record)
    }
}

/// Refusals made by the staged encoder before bytes are produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionDecisionCodecError {
    WrongIdentityKind,
    UnsupportedSelector,
    NonCanonicalComparison,
}

impl fmt::Display for AdmissionDecisionCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AdmissionDecision cannot be encoded: {self:?}")
    }
}

impl std::error::Error for AdmissionDecisionCodecError {}

fn validate_encodable_atom(atom: &AdmissionAtom) -> Result<(), AdmissionDecisionCodecError> {
    match atom {
        AdmissionAtom::Outcome { .. } => Ok(()),
        AdmissionAtom::Disposition {
            attempt: Some(RouteAttempt::NeverLaunched(_)),
            ..
        }
        | AdmissionAtom::Exhausted(_) => Err(AdmissionDecisionCodecError::UnsupportedSelector),
        AdmissionAtom::Disposition {
            disposition,
            detail,
            attempt,
            ..
        } => {
            if let Some(detail) = detail {
                validate_detail(detail)?;
            }
            if detail.is_some() && attempt.is_some()
                || detail
                    .as_ref()
                    .is_some_and(|detail| detail.code.disposition() != *disposition)
                || attempt.is_some_and(|attempt| !consumer_attempt_permits(attempt, *disposition))
            {
                return Err(AdmissionDecisionCodecError::UnsupportedSelector);
            }
            if matches!(
                attempt,
                Some(RouteAttempt::Exited(_) | RouteAttempt::Signalled(_) | RouteAttempt::TimedOut)
                    | None
            ) {
                Ok(())
            } else {
                Err(AdmissionDecisionCodecError::UnsupportedSelector)
            }
        }
        AdmissionAtom::Value { path, comparison } => {
            if matches!(path.source, AdmissionValueSource::ExpansionItem) {
                return Err(AdmissionDecisionCodecError::UnsupportedSelector);
            }
            validate_comparison(comparison)
        }
    }
}

// Keep this in sync with `giwri_grammar::admission_predicate`'s
// `consumer_attempt_permits`: consumer selectors intentionally have their own
// grammar rule for exit-attempt predicates, distinct from terminal-class
// construction's `RouteAttempt::permits_disposition` rule.
fn consumer_attempt_permits(
    attempt: RouteAttempt,
    disposition: giwri_grammar::Disposition,
) -> bool {
    match attempt {
        RouteAttempt::Exited(_) => matches!(
            disposition,
            giwri_grammar::Disposition::Resolved
                | giwri_grammar::Disposition::ContractFailed
                | giwri_grammar::Disposition::ExecutionFailed
        ),
        _ => attempt.permits_disposition(disposition),
    }
}

fn validate_detail(detail: &RouteDetail) -> Result<(), AdmissionDecisionCodecError> {
    let valid = matches!(
        (&detail.evidence, detail.code.evidence_shape()),
        (None, _)
            | (
                Some(RouteDetailEvidence::ExitCode(_)),
                EvidenceShape::ExitCode
            )
            | (Some(RouteDetailEvidence::Signal(_)), EvidenceShape::Signal)
            | (Some(RouteDetailEvidence::Slot(_)), EvidenceShape::Slot)
    );
    if valid {
        Ok(())
    } else {
        Err(AdmissionDecisionCodecError::UnsupportedSelector)
    }
}

fn validate_comparison(comparison: &RouteComparison) -> Result<(), AdmissionDecisionCodecError> {
    let scalar_kind = |value: &CanonicalJson| {
        if value.items().is_some() || value.members().is_some() {
            None
        } else if value.text().is_some() {
            Some(0)
        } else if value.as_bool().is_some() {
            Some(1)
        } else if *value == CanonicalJson::null() {
            Some(2)
        } else {
            Some(3)
        }
    };
    match comparison {
        RouteComparison::Eq(value) if scalar_kind(value).is_some() => Ok(()),
        RouteComparison::In(values) if !values.is_empty() => {
            let mut prior: Option<Vec<u8>> = None;
            let mut expected_kind = None;
            for value in values {
                let Some(kind) = scalar_kind(value) else {
                    return Err(AdmissionDecisionCodecError::UnsupportedSelector);
                };
                if expected_kind.is_some_and(|expected| expected != kind) {
                    return Err(AdmissionDecisionCodecError::UnsupportedSelector);
                }
                expected_kind = Some(kind);
                let bytes = value.to_canonical_bytes();
                if prior.as_ref().is_some_and(|previous| previous >= &bytes) {
                    return Err(AdmissionDecisionCodecError::NonCanonicalComparison);
                }
                prior = Some(bytes);
            }
            Ok(())
        }
        RouteComparison::Lt(value)
        | RouteComparison::Le(value)
        | RouteComparison::Gt(value)
        | RouteComparison::Ge(value) => CanonicalJson::exact_integer(*value)
            .map(|_| ())
            .map_err(|_| AdmissionDecisionCodecError::UnsupportedSelector),
        _ => Err(AdmissionDecisionCodecError::UnsupportedSelector),
    }
}

fn id_value(id: RecordId) -> CanonicalJson {
    CanonicalJson::string(id.to_string())
}

fn name_array(names: &[Name]) -> CanonicalJson {
    CanonicalJson::array(
        names
            .iter()
            .map(|name| CanonicalJson::string(name.as_str())),
    )
}

fn key_value(key: &AdmissionDecisionKey) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member(
            "anchors",
            CanonicalJson::array(key.anchors.iter().copied().map(id_value)),
        ),
        member("consumer", CanonicalJson::string(key.consumer.as_str())),
        member("scope_continuation", id_value(key.scope_continuation)),
        member(
            "scope_path",
            CanonicalJson::array(key.scope_path.iter().copied().map(id_value)),
        ),
    ])
}

// clone-accepted: AdmissionDecision keys preserve their own anchor and scope invariants; sharing GroupStop's decoder would couple distinct authoritative record contracts.
fn decode_key(reader: &BodyReader<'_>) -> Result<AdmissionDecisionKey, RecordDecodeError> {
    let scope = typed_reference(
        reader,
        "scope_continuation",
        RecordKind::ExecutionContinuation,
    )?;
    let consumer = reader.named("consumer", |text| text.parse::<Name>().ok())?;
    let scope_path = reader
        .array("scope_path")?
        .iter()
        .map(|value| decode_id(value, RecordKind::LoopVisit, "scope_path"))
        .collect::<Result<Vec<_>, _>>()?;
    let anchors = reader
        .array("anchors")?
        .iter()
        .map(|value| decode_any_id(value, "anchors"))
        .collect::<Result<Vec<_>, _>>()?;
    let key =
        AdmissionDecisionKey::new(scope, consumer, scope_path, anchors).map_err(
            |error| match error {
                AdmissionSemanticsError::DuplicateScopePath => {
                    BodyReader::wrong_shape("key.scope_path", "unique ordered LoopVisit identities")
                }
                AdmissionSemanticsError::DuplicateAnchor => {
                    BodyReader::wrong_shape("key.anchors", "unique canonical anchor identities")
                }
                _ => BodyReader::wrong_shape("key", "a valid admission decision key"),
            },
        )?;
    let raw_anchors = reader
        .array("anchors")?
        .iter()
        .map(|value| value.text().unwrap_or_default().to_owned())
        .collect::<Vec<_>>();
    if key
        .anchors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        != raw_anchors
    {
        return Err(BodyReader::wrong_shape(
            "key.anchors",
            "sorted unique anchor identities",
        ));
    }
    Ok(key)
}

fn decode_id(
    value: &CanonicalJson,
    kind: RecordKind,
    member_name: &str,
) -> Result<RecordId, RecordDecodeError> {
    decode_any_id(value, member_name).and_then(|id| {
        if id.kind() == kind {
            Ok(id)
        } else {
            Err(BodyReader::wrong_shape(
                member_name,
                "the expected record family",
            ))
        }
    })
}

fn decode_any_id(value: &CanonicalJson, member_name: &str) -> Result<RecordId, RecordDecodeError> {
    value
        .text()
        .and_then(|text| text.parse::<RecordId>().ok())
        .ok_or_else(|| BodyReader::wrong_shape(member_name, "a typed record identity"))
}

fn atom_value(atom: &AdmissionAtom) -> CanonicalJson {
    match atom {
        AdmissionAtom::Outcome { producer, outcome } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("outcome")),
                member("outcome", CanonicalJson::string(outcome.as_str())),
                member("producer", CanonicalJson::string(producer.as_str())),
            ])
        }
        AdmissionAtom::Disposition {
            producer,
            disposition,
            detail,
            attempt,
        } => {
            let mut members = vec![
                member("disposition", CanonicalJson::string(disposition.key())),
                member("kind", CanonicalJson::string("disposition")),
                member("producer", CanonicalJson::string(producer.as_str())),
            ];
            if let Some(detail) = detail {
                members.push(member("detail", detail_value(detail)));
            }
            if let Some(attempt) = attempt {
                members.push(member(
                    "attempt",
                    attempt_value(*attempt).expect("record construction validates attempts"),
                ));
            }
            CanonicalJson::object_of_distinct_members(members)
        }
        AdmissionAtom::Value { path, comparison } => {
            CanonicalJson::object_of_distinct_members(vec![
                member(
                    "comparison",
                    comparison_value(comparison)
                        .expect("record construction validates comparisons"),
                ),
                member("kind", CanonicalJson::string("value")),
                member("path", path_value(path)),
            ])
        }
        AdmissionAtom::Exhausted(entry) => CanonicalJson::object_of_distinct_members(vec![
            member("entry", CanonicalJson::string(entry.as_str())),
            member("kind", CanonicalJson::string("exhausted")),
        ]),
    }
}

fn decode_atom(reader: &BodyReader<'_>) -> Result<AdmissionAtom, RecordDecodeError> {
    match reader.text("kind")? {
        "outcome" => Ok(AdmissionAtom::Outcome {
            producer: reader.named("producer", |v| v.parse().ok())?,
            outcome: reader.named("outcome", |v| v.parse().ok())?,
        }),
        "disposition" => {
            let producer = reader.named("producer", |v| v.parse().ok())?;
            let disposition = giwri_grammar::Disposition::from_key(reader.text("disposition")?)
                .ok_or_else(|| {
                    BodyReader::wrong_shape("disposition", "a registered disposition")
                })?;
            let detail = reader
                .optional_member("detail")
                .map(|value| BodyReader::item("detail", value, decode_detail))
                .transpose()?;
            let attempt = reader
                .optional_member("attempt")
                .map(|value| BodyReader::item("attempt", value, decode_attempt))
                .transpose()?;
            Ok(AdmissionAtom::Disposition {
                producer,
                disposition,
                detail,
                attempt,
            })
        }
        "value" => Ok(AdmissionAtom::Value {
            path: reader.object("path", decode_path)?,
            comparison: reader.object("comparison", decode_comparison)?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "matched_alternative.kind".to_owned(),
            value: value.to_owned(),
        }),
    }
}

fn path_value(path: &AdmissionValuePath) -> CanonicalJson {
    let source = match &path.source {
        AdmissionValueSource::Invocation(name) => CanonicalJson::object_of_distinct_members(vec![
            member("argument", CanonicalJson::string(name.as_str())),
            member("kind", CanonicalJson::string("invocation")),
        ]),
        AdmissionValueSource::ProjectCapture => {
            CanonicalJson::object_of_distinct_members(vec![member(
                "kind",
                CanonicalJson::string("project_capture"),
            )])
        }
        AdmissionValueSource::ExpansionItem => {
            CanonicalJson::object_of_distinct_members(vec![member(
                "kind",
                CanonicalJson::string("expansion_item"),
            )])
        }
        AdmissionValueSource::Slot(slot) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("slot")),
            member("producer", CanonicalJson::string(slot.producer.as_str())),
            member("slot", CanonicalJson::string(slot.slot.as_str())),
        ]),
        AdmissionValueSource::Disposition(name) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("disposition")),
            member("producer", CanonicalJson::string(name.as_str())),
        ]),
        AdmissionValueSource::State { entry, slot } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("entry", CanonicalJson::string(entry.as_str())),
                member("kind", CanonicalJson::string("state")),
                member("slot", CanonicalJson::string(slot.as_str())),
            ])
        }
        AdmissionValueSource::Iteration { entry, field } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("entry", CanonicalJson::string(entry.as_str())),
                member(
                    "field",
                    CanonicalJson::string(match field {
                        IterationField::Number => "number",
                        IterationField::MaxVisits => "max_visits",
                    }),
                ),
                member("kind", CanonicalJson::string("iteration")),
            ])
        }
    };
    CanonicalJson::object_of_distinct_members(vec![
        member("fields", name_array(&path.fields)),
        member("source", source),
    ])
}

fn decode_path(reader: &BodyReader<'_>) -> Result<AdmissionValuePath, RecordDecodeError> {
    let source = reader.object("source", |source| {
        Ok(match source.text("kind")? {
            "invocation" => {
                AdmissionValueSource::Invocation(source.named("argument", |v| v.parse().ok())?)
            }
            "project_capture" => AdmissionValueSource::ProjectCapture,
            "slot" => AdmissionValueSource::Slot(SlotRef {
                producer: source.named("producer", |v| v.parse().ok())?,
                slot: source.named("slot", |v| v.parse().ok())?,
            }),
            "disposition" => {
                AdmissionValueSource::Disposition(source.named("producer", |v| v.parse().ok())?)
            }
            "state" => AdmissionValueSource::State {
                entry: source.named("entry", |v| v.parse().ok())?,
                slot: source.named("slot", |v| v.parse().ok())?,
            },
            "iteration" => AdmissionValueSource::Iteration {
                entry: source.named("entry", |v| v.parse().ok())?,
                field: match source.text("field")? {
                    "number" => IterationField::Number,
                    "max_visits" => IterationField::MaxVisits,
                    other => {
                        return Err(RecordDecodeError::UnreadableValue {
                            member: "path.source.field".into(),
                            value: other.into(),
                        });
                    }
                },
            },
            "expansion_item" => {
                return Err(BodyReader::wrong_shape(
                    "path.source",
                    "a supported value source",
                ));
            }
            value => {
                return Err(RecordDecodeError::UnreadableValue {
                    member: "path.source.kind".into(),
                    value: value.into(),
                });
            }
        })
    })?;
    let fields = decode_names(reader, "fields")?;
    Ok(AdmissionValuePath { source, fields })
}

fn decode_names(reader: &BodyReader<'_>, name: &str) -> Result<Vec<Name>, RecordDecodeError> {
    reader
        .array(name)?
        .iter()
        .map(|value| {
            value
                .text()
                .and_then(|text| text.parse().ok())
                .ok_or_else(|| BodyReader::wrong_shape(name, "typed names"))
        })
        .collect()
}

fn comparison_value(
    comparison: &RouteComparison,
) -> Result<CanonicalJson, AdmissionDecisionCodecError> {
    validate_comparison(comparison)?;
    let (operator, value) = match comparison {
        RouteComparison::Eq(value) => ("eq", value.clone()),
        RouteComparison::In(values) => ("in", CanonicalJson::array(values.clone())),
        RouteComparison::Lt(value) => (
            "lt",
            CanonicalJson::exact_integer(*value).expect("validated exact integer"),
        ),
        RouteComparison::Le(value) => (
            "le",
            CanonicalJson::exact_integer(*value).expect("validated exact integer"),
        ),
        RouteComparison::Gt(value) => (
            "gt",
            CanonicalJson::exact_integer(*value).expect("validated exact integer"),
        ),
        RouteComparison::Ge(value) => (
            "ge",
            CanonicalJson::exact_integer(*value).expect("validated exact integer"),
        ),
    };
    Ok(CanonicalJson::object_of_distinct_members(vec![
        member("operator", CanonicalJson::string(operator)),
        member("value", value),
    ]))
}

fn decode_comparison(reader: &BodyReader<'_>) -> Result<RouteComparison, RecordDecodeError> {
    let operator = reader.text("operator")?;
    let value = reader.required_member("value")?.clone();
    let number = || {
        value
            .integral()
            .ok_or_else(|| BodyReader::wrong_shape("comparison.value", "an exact integer"))
    };
    let comparison = match operator {
        "eq" => RouteComparison::Eq(value),
        "in" => RouteComparison::In(
            value
                .items()
                .ok_or_else(|| BodyReader::wrong_shape("comparison.value", "an array"))?
                .to_vec(),
        ),
        "lt" => RouteComparison::Lt(number()?),
        "le" => RouteComparison::Le(number()?),
        "gt" => RouteComparison::Gt(number()?),
        "ge" => RouteComparison::Ge(number()?),
        other => {
            return Err(RecordDecodeError::UnreadableValue {
                member: "comparison.operator".into(),
                value: other.into(),
            });
        }
    };
    validate_comparison(&comparison)
        .map_err(|_| BodyReader::wrong_shape("comparison", "a supported canonical comparison"))?;
    Ok(comparison)
}

fn detail_value(detail: &RouteDetail) -> CanonicalJson {
    let mut members = vec![member("code", CanonicalJson::string(detail.code.keyword()))];
    match &detail.evidence {
        Some(RouteDetailEvidence::ExitCode(code)) => {
            members.push(member("exit_code", CanonicalJson::integer(*code)));
        }
        Some(RouteDetailEvidence::Signal(signal)) => {
            members.push(member("signal", CanonicalJson::integer(*signal)));
        }
        Some(RouteDetailEvidence::Slot(slot)) => {
            members.push(member("slot", CanonicalJson::string(slot.as_str())));
        }
        None => {}
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn decode_detail(reader: &BodyReader<'_>) -> Result<RouteDetail, RecordDecodeError> {
    let code = DetailCode::of_keyword(reader.text("code")?)
        .ok_or_else(|| BodyReader::wrong_shape("detail.code", "a registered detail code"))?;
    let evidence = match code.evidence_shape() {
        EvidenceShape::ExitCode => reader
            .optional_member("exit_code")
            .map(|v| {
                v.integral()
                    .and_then(|n| i32::try_from(n).ok())
                    .map(RouteDetailEvidence::ExitCode)
                    .ok_or_else(|| BodyReader::wrong_shape("detail.exit_code", "an i32"))
            })
            .transpose()?,
        EvidenceShape::Signal => reader
            .optional_member("signal")
            .map(|v| {
                v.integral()
                    .and_then(|n| i32::try_from(n).ok())
                    .map(RouteDetailEvidence::Signal)
                    .ok_or_else(|| BodyReader::wrong_shape("detail.signal", "an i32"))
            })
            .transpose()?,
        EvidenceShape::Slot => reader
            .optional_member("slot")
            .map(|v| {
                v.text()
                    .and_then(|text| text.parse().ok())
                    .map(RouteDetailEvidence::Slot)
                    .ok_or_else(|| BodyReader::wrong_shape("detail.slot", "a typed slot name"))
            })
            .transpose()?,
        EvidenceShape::Absent | EvidenceShape::Bindings | EvidenceShape::GroupStop => None,
    };
    Ok(RouteDetail { code, evidence })
}

fn attempt_value(attempt: RouteAttempt) -> Result<CanonicalJson, AdmissionDecisionCodecError> {
    let (kind, member_name, value) = match attempt {
        RouteAttempt::Exited(code) => ("exited", Some("code"), Some(CanonicalJson::integer(code))),
        RouteAttempt::Signalled(signal) => (
            "signalled",
            Some("signal"),
            Some(CanonicalJson::integer(signal)),
        ),
        RouteAttempt::TimedOut => ("timed_out", None, None),
        RouteAttempt::NeverLaunched(_) => {
            return Err(AdmissionDecisionCodecError::UnsupportedSelector);
        }
    };
    let mut members = vec![member("kind", CanonicalJson::string(kind))];
    if let (Some(name), Some(value)) = (member_name, value) {
        members.push(member(name, value));
    }
    Ok(CanonicalJson::object_of_distinct_members(members))
}

fn decode_attempt(reader: &BodyReader<'_>) -> Result<RouteAttempt, RecordDecodeError> {
    match reader.text("kind")? {
        "exited" => Ok(RouteAttempt::Exited(
            i32::try_from(reader.integral("code")?)
                .map_err(|_| BodyReader::wrong_shape("attempt.code", "an i32"))?,
        )),
        "signalled" => Ok(RouteAttempt::Signalled(
            i32::try_from(reader.integral("signal")?)
                .map_err(|_| BodyReader::wrong_shape("attempt.signal", "an i32"))?,
        )),
        "timed_out" => Ok(RouteAttempt::TimedOut),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "attempt.kind".into(),
            value: value.into(),
        }),
    }
}

fn evidence_value(evidence: &PredicateEvidence) -> CanonicalJson {
    match evidence {
        PredicateEvidence::Outcome {
            activation,
            resolution,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("activation", id_value(*activation)),
            member("kind", CanonicalJson::string("outcome")),
            member("resolution", id_value(*resolution)),
        ]),
        PredicateEvidence::Disposition {
            fate,
            waking_result,
        } => {
            let mut members = vec![
                member("fate", fate_value(fate)),
                member("kind", CanonicalJson::string("disposition")),
            ];
            if let Some(waking) = waking_result {
                members.push(member("waking_result", id_value(*waking)));
            }
            CanonicalJson::object_of_distinct_members(members)
        }
        PredicateEvidence::Value(value) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("value")),
            member("source", value_evidence_value(value)),
        ]),
        PredicateEvidence::Unsupported(_) => {
            unreachable!("semantic constructor rejects unsupported evidence")
        }
    }
}

fn value_evidence_value(evidence: &ValueEvidence) -> CanonicalJson {
    match evidence {
        ValueEvidence::InvocationArgument { values, argument } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("argument", CanonicalJson::string(argument.as_str())),
                member("kind", CanonicalJson::string("invocation")),
                member("values", id_value(*values)),
            ])
        }
        ValueEvidence::ProjectCapture { graph, capture } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("capture", id_value(*capture)),
                member("graph", id_value(*graph)),
                member("kind", CanonicalJson::string("project_capture")),
            ])
        }
        ValueEvidence::Slot {
            activation,
            resolution,
            slot,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("activation", id_value(*activation)),
            member("kind", CanonicalJson::string("slot")),
            member("resolution", id_value(*resolution)),
            member("slot", CanonicalJson::string(slot.as_str())),
        ]),
        ValueEvidence::Disposition { fate } => CanonicalJson::object_of_distinct_members(vec![
            member("fate", fate_value(fate)),
            member("kind", CanonicalJson::string("disposition")),
        ]),
        ValueEvidence::State { visit, slot } => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("state")),
            member("slot", CanonicalJson::string(slot.as_str())),
            member("visit", id_value(*visit)),
        ]),
        ValueEvidence::Iteration { visit } => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("iteration")),
            member("visit", id_value(*visit)),
        ]),
        ValueEvidence::Unsupported(_) => {
            unreachable!("semantic constructor rejects unsupported evidence")
        }
    }
}

fn fate_value(fate: &SettledFateEvidence) -> CanonicalJson {
    match fate {
        SettledFateEvidence::Resolved {
            activation,
            resolution,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("activation", id_value(*activation)),
            member("kind", CanonicalJson::string("resolved")),
            member("resolution", id_value(*resolution)),
        ]),
        SettledFateEvidence::Terminal {
            activation,
            disposition,
        } => CanonicalJson::object_of_distinct_members(vec![
            member("activation", id_value(*activation)),
            member("disposition", id_value(*disposition)),
            member("kind", CanonicalJson::string("terminal")),
        ]),
    }
}

fn decode_evidence(reader: &BodyReader<'_>) -> Result<PredicateEvidence, RecordDecodeError> {
    match reader.text("kind")? {
        "outcome" => Ok(PredicateEvidence::Outcome {
            activation: typed_reference(reader, "activation", RecordKind::Activation)?,
            resolution: typed_reference(reader, "resolution", RecordKind::ActivationResolution)?,
        }),
        "disposition" => Ok(PredicateEvidence::Disposition {
            fate: reader.object("fate", decode_fate)?,
            waking_result: reader
                .optional_member("waking_result")
                .map(|v| {
                    v.text()
                        .and_then(|text| text.parse().ok())
                        .filter(|id: &RecordId| id.kind() == RecordKind::WakingResult)
                        .ok_or_else(|| {
                            BodyReader::wrong_shape("waking_result", "a WakingResult identity")
                        })
                })
                .transpose()?,
        }),
        "value" => Ok(PredicateEvidence::Value(
            reader.object("source", decode_value_evidence)?,
        )),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "evaluated_evidence.kind".into(),
            value: value.into(),
        }),
    }
}

fn decode_value_evidence(reader: &BodyReader<'_>) -> Result<ValueEvidence, RecordDecodeError> {
    match reader.text("kind")? {
        "invocation" => Ok(ValueEvidence::InvocationArgument {
            values: typed_reference(reader, "values", RecordKind::InvocationValues)?,
            argument: reader.named("argument", |v| v.parse().ok())?,
        }),
        "project_capture" => Ok(ValueEvidence::ProjectCapture {
            graph: typed_reference(reader, "graph", RecordKind::GraphInstance)?,
            capture: typed_reference(reader, "capture", RecordKind::Capture)?,
        }),
        "slot" => Ok(ValueEvidence::Slot {
            activation: typed_reference(reader, "activation", RecordKind::Activation)?,
            resolution: typed_reference(reader, "resolution", RecordKind::ActivationResolution)?,
            slot: reader.named("slot", |v| v.parse().ok())?,
        }),
        "disposition" => Ok(ValueEvidence::Disposition {
            fate: reader.object("fate", decode_fate)?,
        }),
        "state" => Ok(ValueEvidence::State {
            visit: typed_reference(reader, "visit", RecordKind::LoopVisit)?,
            slot: reader.named("slot", |v| v.parse().ok())?,
        }),
        "iteration" => Ok(ValueEvidence::Iteration {
            visit: typed_reference(reader, "visit", RecordKind::LoopVisit)?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "evaluated_evidence.source.kind".into(),
            value: value.into(),
        }),
    }
}

fn decode_fate(reader: &BodyReader<'_>) -> Result<SettledFateEvidence, RecordDecodeError> {
    match reader.text("kind")? {
        "resolved" => Ok(SettledFateEvidence::Resolved {
            activation: typed_reference(reader, "activation", RecordKind::Activation)?,
            resolution: typed_reference(reader, "resolution", RecordKind::ActivationResolution)?,
        }),
        "terminal" => Ok(SettledFateEvidence::Terminal {
            activation: typed_reference(reader, "activation", RecordKind::Activation)?,
            disposition: typed_reference(reader, "disposition", RecordKind::TerminalDisposition)?,
        }),
        value => Err(RecordDecodeError::UnreadableValue {
            member: "fate.kind".into(),
            value: value.into(),
        }),
    }
}

/// A local shape error; no error here asserts cross-record validity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmissionSemanticsError {
    WrongRecordKind,
    DuplicateScopePath,
    DuplicateAnchor,
    AlternativeEvidenceShape,
    SelectorEvidenceMismatch,
    UnsupportedEvidence,
    EvidenceSourceMismatch,
}

impl fmt::Display for AdmissionSemanticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid staged admission semantics: {self:?}")
    }
}

impl std::error::Error for AdmissionSemanticsError {}

fn require_kind(id: RecordId, expected: RecordKind) -> Result<(), AdmissionSemanticsError> {
    if id.kind() == expected {
        Ok(())
    } else {
        Err(AdmissionSemanticsError::WrongRecordKind)
    }
}

// clone-accepted: the staged admission codec independently validates canonical key identities; sharing GroupStop's small helper would couple versioned record families.
fn has_duplicates(ids: &[RecordId]) -> bool {
    let mut rendered = ids.iter().map(ToString::to_string).collect::<Vec<_>>();
    rendered.sort();
    rendered.windows(2).any(|pair| pair[0] == pair[1])
}

fn validate_evidence(
    selector: &AdmissionAtom,
    evidence: &PredicateEvidence,
) -> Result<(), AdmissionSemanticsError> {
    use AdmissionSemanticsError as Error;
    match (selector, evidence) {
        (
            AdmissionAtom::Outcome { .. },
            PredicateEvidence::Outcome {
                activation,
                resolution,
            },
        ) => {
            require_kind(*activation, RecordKind::Activation)?;
            require_kind(*resolution, RecordKind::ActivationResolution)
        }
        (
            AdmissionAtom::Disposition {
                disposition: selected,
                attempt,
                ..
            },
            PredicateEvidence::Disposition {
                fate,
                waking_result,
            },
        ) => validate_settled_fate(Some(*selected), fate, *attempt, *waking_result),
        (AdmissionAtom::Value { path, .. }, PredicateEvidence::Value(source)) => {
            validate_value_source(&path.source, source)
        }
        (_, PredicateEvidence::Unsupported(_)) => Err(Error::UnsupportedEvidence),
        _ => Err(Error::SelectorEvidenceMismatch),
    }
}

fn validate_value_source(
    selector: &AdmissionValueSource,
    evidence: &ValueEvidence,
) -> Result<(), AdmissionSemanticsError> {
    use AdmissionSemanticsError as Error;
    match (selector, evidence) {
        (
            AdmissionValueSource::Invocation(name),
            ValueEvidence::InvocationArgument { values, argument },
        ) => {
            require_kind(*values, RecordKind::InvocationValues)?;
            if name == argument {
                Ok(())
            } else {
                Err(Error::EvidenceSourceMismatch)
            }
        }
        (
            AdmissionValueSource::ProjectCapture,
            ValueEvidence::ProjectCapture { graph, capture },
        ) => {
            require_kind(*graph, RecordKind::GraphInstance)?;
            require_kind(*capture, RecordKind::Capture)
        }
        (
            AdmissionValueSource::Slot(slot_ref),
            ValueEvidence::Slot {
                activation,
                resolution,
                slot,
            },
        ) => {
            require_kind(*activation, RecordKind::Activation)?;
            require_kind(*resolution, RecordKind::ActivationResolution)?;
            if &slot_ref.slot == slot {
                Ok(())
            } else {
                Err(Error::EvidenceSourceMismatch)
            }
        }
        (AdmissionValueSource::Disposition(_), ValueEvidence::Disposition { fate }) => {
            validate_settled_fate(None, fate, None, None)
        }
        (
            AdmissionValueSource::State { slot: selected, .. },
            ValueEvidence::State { visit, slot },
        ) => {
            require_kind(*visit, RecordKind::LoopVisit)?;
            if selected == slot {
                Ok(())
            } else {
                Err(Error::EvidenceSourceMismatch)
            }
        }
        (AdmissionValueSource::Iteration { .. }, ValueEvidence::Iteration { visit }) => {
            require_kind(*visit, RecordKind::LoopVisit)
        }
        (_, ValueEvidence::Unsupported(_)) => Err(Error::UnsupportedEvidence),
        _ => Err(Error::SelectorEvidenceMismatch),
    }
}

fn validate_settled_fate(
    expected: Option<giwri_grammar::Disposition>,
    fate: &SettledFateEvidence,
    attempt_selector: Option<giwri_grammar::RouteAttempt>,
    waking_result: Option<RecordId>,
) -> Result<(), AdmissionSemanticsError> {
    use AdmissionSemanticsError as Error;
    match fate {
        SettledFateEvidence::Resolved {
            activation,
            resolution,
        } => {
            require_kind(*activation, RecordKind::Activation)?;
            require_kind(*resolution, RecordKind::ActivationResolution)?;
            if expected.is_some_and(|d| d != giwri_grammar::Disposition::Resolved) {
                return Err(Error::EvidenceSourceMismatch);
            }
        }
        SettledFateEvidence::Terminal {
            activation,
            disposition,
        } => {
            require_kind(*activation, RecordKind::Activation)?;
            require_kind(*disposition, RecordKind::TerminalDisposition)?;
            if expected == Some(giwri_grammar::Disposition::Resolved) {
                return Err(Error::EvidenceSourceMismatch);
            }
        }
    }
    if let Some(waking) = waking_result {
        require_kind(waking, RecordKind::WakingResult)?;
    }
    if attempt_selector.is_some() != waking_result.is_some() {
        return Err(Error::EvidenceSourceMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{RecordId, RecordKind};
    use giwri_grammar::{AdmissionAtom, AdmissionValuePath, Name};

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn outcome_atom() -> (AdmissionAtom, EvaluatedPredicateAtom) {
        let selector = AdmissionAtom::Outcome {
            producer: Name::new("gate").unwrap(),
            outcome: Name::new("accept").unwrap(),
        };
        let evidence = PredicateEvidence::Outcome {
            activation: id(RecordKind::Activation),
            resolution: id(RecordKind::ActivationResolution),
        };
        let evaluated = EvaluatedPredicateAtom::new(selector.clone(), evidence).unwrap();
        (selector, evaluated)
    }

    fn decision_record(owner: RecordId) -> AdmissionDecisionRecord {
        let scope = id(RecordKind::ExecutionContinuation);
        let anchor_a = id(RecordKind::Activation);
        let anchor_b = id(RecordKind::ActivationResolution);
        let key = AdmissionDecisionKey::new(
            scope,
            Name::new("consumer").unwrap(),
            vec![id(RecordKind::LoopVisit)],
            vec![anchor_b, anchor_a],
        )
        .unwrap();
        let (selector, evaluated) = outcome_atom();
        let semantics =
            AdmissionDecisionSemantics::new(key, owner, vec![selector], vec![evaluated]).unwrap();
        AdmissionDecisionRecord::new(id(RecordKind::AdmissionDecision), semantics).unwrap()
    }

    fn disposition_record(
        disposition: giwri_grammar::Disposition,
        detail: Option<RouteDetail>,
        attempt: Option<RouteAttempt>,
    ) -> AdmissionDecisionRecord {
        let selector = AdmissionAtom::Disposition {
            producer: Name::new("worker").unwrap(),
            disposition,
            detail,
            attempt,
        };
        let evidence = PredicateEvidence::Disposition {
            fate: SettledFateEvidence::Terminal {
                activation: id(RecordKind::Activation),
                disposition: id(RecordKind::TerminalDisposition),
            },
            waking_result: selector_attempt(&selector).then(|| id(RecordKind::WakingResult)),
        };
        let evaluated = EvaluatedPredicateAtom::new(selector.clone(), evidence).unwrap();
        let key = AdmissionDecisionKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("consumer").unwrap(),
            vec![],
            vec![],
        )
        .unwrap();
        let semantics = AdmissionDecisionSemantics::new(
            key,
            id(RecordKind::ExecutionContinuation),
            vec![selector],
            vec![evaluated],
        )
        .unwrap();
        AdmissionDecisionRecord {
            id: id(RecordKind::AdmissionDecision),
            semantics,
        }
    }

    fn selector_attempt(atom: &AdmissionAtom) -> bool {
        matches!(
            atom,
            AdmissionAtom::Disposition {
                attempt: Some(_),
                ..
            }
        )
    }

    fn replace_member(body: &[u8], name: &str, value: giwri_domain::CanonicalJson) -> Vec<u8> {
        let parsed = giwri_domain::CanonicalJson::parse(body).unwrap();
        let mut members = parsed.members().unwrap().to_vec();
        let (_, existing) = members.iter_mut().find(|(key, _)| key == name).unwrap();
        *existing = value;
        giwri_domain::CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    #[test]
    fn disposition_selectors_refuse_conflicting_detail_attempt_and_disposition() {
        let nonzero_exit = || RouteDetail {
            code: DetailCode::NonzeroExit,
            evidence: Some(RouteDetailEvidence::ExitCode(9)),
        };
        let malformed = [
            disposition_record(
                giwri_grammar::Disposition::ContractFailed,
                Some(nonzero_exit()),
                None,
            ),
            disposition_record(
                giwri_grammar::Disposition::ExecutionFailed,
                Some(nonzero_exit()),
                Some(RouteAttempt::Exited(9)),
            ),
            disposition_record(
                giwri_grammar::Disposition::ContractFailed,
                None,
                Some(RouteAttempt::Signalled(9)),
            ),
        ];
        for record in malformed {
            assert!(
                AdmissionDecisionRecord::decode(&record.to_canonical_bytes()).is_err(),
                "decoder accepted {:?}",
                record.semantics
            );
            let in_memory = AdmissionDecisionRecord::new(record.id, record.semantics.clone());
            assert!(
                in_memory.is_err(),
                "constructor accepted {:?}",
                record.semantics
            );
        }
    }

    #[test]
    fn repeated_scope_visit_ids_are_refused_by_key_and_decoder() {
        let repeated = id(RecordKind::LoopVisit);
        assert!(
            AdmissionDecisionKey::new(
                id(RecordKind::ExecutionContinuation),
                Name::new("consumer").unwrap(),
                vec![repeated, repeated],
                vec![],
            )
            .is_err()
        );

        let record = decision_record(id(RecordKind::ExecutionContinuation));
        let bytes = record.to_canonical_bytes();
        let parsed = CanonicalJson::parse(&bytes).unwrap();
        let mut body_members = parsed.members().unwrap().to_vec();
        let (_, key) = body_members
            .iter_mut()
            .find(|(name, _)| name == "key")
            .unwrap();
        let mut key_members = key.members().unwrap().to_vec();
        let (_, scope_path) = key_members
            .iter_mut()
            .find(|(name, _)| name == "scope_path")
            .unwrap();
        let visit = scope_path.items().unwrap()[0].clone();
        *scope_path = CanonicalJson::array([visit.clone(), visit]);
        *key = CanonicalJson::object_of_distinct_members(key_members);
        let malformed =
            CanonicalJson::object_of_distinct_members(body_members).to_canonical_bytes();
        assert!(AdmissionDecisionRecord::decode(&malformed).is_err());
    }

    #[test]
    fn key_sorts_anchor_ids_but_preserves_scope_path_order() {
        let scope = id(RecordKind::ExecutionContinuation);
        let first = id(RecordKind::LoopVisit);
        let second = id(RecordKind::LoopVisit);
        let (low, high) = if first.to_string() < second.to_string() {
            (first, second)
        } else {
            (second, first)
        };
        let anchor_a = id(RecordKind::Activation);
        let anchor_b = id(RecordKind::ActivationResolution);
        let (anchor_low, anchor_high) = if anchor_a.to_string() < anchor_b.to_string() {
            (anchor_a, anchor_b)
        } else {
            (anchor_b, anchor_a)
        };
        let key = AdmissionDecisionKey::new(
            scope,
            Name::new("consumer").unwrap(),
            vec![high, low],
            vec![anchor_high, anchor_low],
        )
        .unwrap();
        assert_eq!(key.scope_path(), &[high, low]);
        assert_eq!(key.anchors(), &[anchor_low, anchor_high]);
        assert_ne!(key.scope_path(), &[low, high]);
    }

    #[test]
    fn owner_is_separate_from_scope_key_for_sibling_resumes() {
        let key = AdmissionDecisionKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("consumer").unwrap(),
            vec![],
            vec![id(RecordKind::Activation)],
        )
        .unwrap();
        let first = AdmissionDecisionSemantics::new(
            key.clone(),
            id(RecordKind::ExecutionContinuation),
            vec![outcome_atom().0],
            vec![outcome_atom().1],
        )
        .unwrap();
        let sibling = AdmissionDecisionSemantics::new(
            key.clone(),
            id(RecordKind::ExecutionContinuation),
            vec![outcome_atom().0],
            vec![outcome_atom().1],
        )
        .unwrap();
        assert_eq!(first.key(), sibling.key());
        assert_ne!(first.owner_continuation(), sibling.owner_continuation());
    }

    #[test]
    fn default_entry_can_record_an_empty_matched_alternative() {
        let key = AdmissionDecisionKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("entry").unwrap(),
            vec![],
            vec![],
        )
        .unwrap();
        let semantics = AdmissionDecisionSemantics::new(
            key,
            id(RecordKind::ExecutionContinuation),
            vec![],
            vec![],
        )
        .unwrap();
        assert!(semantics.matched_alternative().is_empty());
        assert!(semantics.evaluated_atoms().is_empty());
    }

    #[test]
    fn semantic_body_comparison_ignores_owner_but_includes_evaluated_facts() {
        let key = AdmissionDecisionKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("consumer").unwrap(),
            vec![],
            vec![id(RecordKind::Activation)],
        )
        .unwrap();
        let selector = AdmissionAtom::Outcome {
            producer: Name::new("gate").unwrap(),
            outcome: Name::new("accept").unwrap(),
        };
        let activation = id(RecordKind::Activation);
        let resolution = id(RecordKind::ActivationResolution);
        let evaluation = |resolution| {
            EvaluatedPredicateAtom::new(
                selector.clone(),
                PredicateEvidence::Outcome {
                    activation,
                    resolution,
                },
            )
            .unwrap()
        };
        let make = |owner, resolution| {
            AdmissionDecisionSemantics::new(
                key.clone(),
                owner,
                vec![selector.clone()],
                vec![evaluation(resolution)],
            )
            .unwrap()
        };
        let original = make(id(RecordKind::ExecutionContinuation), resolution);
        let sibling_owner = make(id(RecordKind::ExecutionContinuation), resolution);
        assert_ne!(original, sibling_owner);
        assert!(original.same_semantic_body_as(&sibling_owner));

        let changed_fact = make(
            id(RecordKind::ExecutionContinuation),
            id(RecordKind::ActivationResolution),
        );
        assert!(!original.same_semantic_body_as(&changed_fact));
    }

    #[test]
    fn evidence_must_match_the_selector_kind() {
        let selector = AdmissionAtom::Outcome {
            producer: Name::new("gate").unwrap(),
            outcome: Name::new("accept").unwrap(),
        };
        let wrong = PredicateEvidence::Disposition {
            fate: SettledFateEvidence::Terminal {
                activation: id(RecordKind::Activation),
                disposition: id(RecordKind::TerminalDisposition),
            },
            waking_result: None,
        };
        assert!(EvaluatedPredicateAtom::new(selector, wrong).is_err());
    }

    #[test]
    fn attempt_selector_requires_waking_result_and_non_attempt_selector_forbids_it() {
        let fate = SettledFateEvidence::Terminal {
            activation: id(RecordKind::Activation),
            disposition: id(RecordKind::TerminalDisposition),
        };
        let with_attempt = AdmissionAtom::Disposition {
            producer: Name::new("worker").unwrap(),
            disposition: giwri_grammar::Disposition::ExecutionFailed,
            detail: None,
            attempt: Some(giwri_grammar::RouteAttempt::Exited(23)),
        };
        assert!(
            EvaluatedPredicateAtom::new(
                with_attempt.clone(),
                PredicateEvidence::Disposition {
                    fate: fate.clone(),
                    waking_result: None,
                },
            )
            .is_err()
        );

        let without_attempt = AdmissionAtom::Disposition {
            producer: Name::new("worker").unwrap(),
            disposition: giwri_grammar::Disposition::ExecutionFailed,
            detail: None,
            attempt: None,
        };
        assert!(
            EvaluatedPredicateAtom::new(
                without_attempt,
                PredicateEvidence::Disposition {
                    fate,
                    waking_result: Some(id(RecordKind::WakingResult)),
                },
            )
            .is_err()
        );
    }

    #[test]
    fn resolved_disposition_uses_activation_resolution_evidence() {
        let selector = AdmissionAtom::Disposition {
            producer: Name::new("worker").unwrap(),
            disposition: giwri_grammar::Disposition::Resolved,
            detail: None,
            attempt: None,
        };
        assert!(
            EvaluatedPredicateAtom::new(
                selector,
                PredicateEvidence::Disposition {
                    fate: SettledFateEvidence::Resolved {
                        activation: id(RecordKind::Activation),
                        resolution: id(RecordKind::ActivationResolution),
                    },
                    waking_result: None,
                },
            )
            .is_ok()
        );
    }

    #[test]
    fn unavailable_evidence_families_fail_explicitly() {
        let selector = AdmissionAtom::Value {
            path: AdmissionValuePath::parse("expansion.item").unwrap(),
            comparison: giwri_grammar::RouteComparison::Eq(giwri_domain::CanonicalJson::string(
                "one",
            )),
        };
        assert!(
            EvaluatedPredicateAtom::new(
                selector,
                PredicateEvidence::Unsupported(UnsupportedEvidence::ExpansionOccurrence),
            )
            .is_err()
        );
    }

    #[test]
    fn versioned_record_round_trips_canonical_key_and_owner() {
        let record = decision_record(id(RecordKind::ExecutionContinuation));
        let bytes = record.to_canonical_bytes();
        let decoded = AdmissionDecisionRecord::decode(&bytes).unwrap();
        assert_eq!(decoded, record);
        assert_eq!(decoded.to_canonical_bytes(), bytes);
        assert_eq!(
            record.semantics().key().anchors(),
            decoded.semantics().key().anchors()
        );
        assert_eq!(record.id().kind(), RecordKind::AdmissionDecision);
    }

    #[test]
    fn codec_round_trips_value_and_attempt_fate_evidence() {
        let value_selector = AdmissionAtom::Value {
            path: AdmissionValuePath::parse("invocation.mode").unwrap(),
            comparison: RouteComparison::Eq(CanonicalJson::string("fast")),
        };
        let value_evidence = PredicateEvidence::Value(ValueEvidence::InvocationArgument {
            values: id(RecordKind::InvocationValues),
            argument: Name::new("mode").unwrap(),
        });
        let disposition_selector = AdmissionAtom::Disposition {
            producer: Name::new("worker").unwrap(),
            disposition: giwri_grammar::Disposition::ExecutionFailed,
            detail: None,
            attempt: Some(RouteAttempt::Exited(17)),
        };
        let disposition_evidence = PredicateEvidence::Disposition {
            fate: SettledFateEvidence::Terminal {
                activation: id(RecordKind::Activation),
                disposition: id(RecordKind::TerminalDisposition),
            },
            waking_result: Some(id(RecordKind::WakingResult)),
        };
        let selectors = vec![value_selector, disposition_selector];
        let evaluated = selectors
            .iter()
            .cloned()
            .zip([value_evidence, disposition_evidence])
            .map(|(selector, evidence)| EvaluatedPredicateAtom::new(selector, evidence).unwrap())
            .collect();
        let key = AdmissionDecisionKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("consumer").unwrap(),
            vec![],
            vec![],
        )
        .unwrap();
        let semantics = AdmissionDecisionSemantics::new(
            key,
            id(RecordKind::ExecutionContinuation),
            selectors,
            evaluated,
        )
        .unwrap();
        let record =
            AdmissionDecisionRecord::new(id(RecordKind::AdmissionDecision), semantics).unwrap();
        let decoded = AdmissionDecisionRecord::decode(&record.to_canonical_bytes()).unwrap();
        assert_eq!(decoded, record);
    }

    #[test]
    fn codec_refuses_unknown_members_and_unknown_schema() {
        let bytes = decision_record(id(RecordKind::ExecutionContinuation)).to_canonical_bytes();
        let parsed = giwri_domain::CanonicalJson::parse(&bytes).unwrap();
        let mut with_unknown = parsed.members().unwrap().to_vec();
        with_unknown.push((
            "unexpected".to_owned(),
            giwri_domain::CanonicalJson::boolean(true),
        ));
        let with_unknown = giwri_domain::CanonicalJson::object_of_distinct_members(with_unknown)
            .to_canonical_bytes();
        assert!(AdmissionDecisionRecord::decode(&with_unknown).is_err());

        let schema = giwri_domain::CanonicalJson::integer(99);
        let wrong_schema = replace_member(&bytes, "schema", schema);
        assert!(AdmissionDecisionRecord::decode(&wrong_schema).is_err());

        let mut body_members = parsed.members().unwrap().to_vec();
        let (_, alternative) = body_members
            .iter_mut()
            .find(|(name, _)| name == "matched_alternative")
            .unwrap();
        let mut atom_members = alternative.items().unwrap()[0].members().unwrap().to_vec();
        atom_members.push((
            "future_selector_field".to_owned(),
            giwri_domain::CanonicalJson::boolean(true),
        ));
        *alternative = giwri_domain::CanonicalJson::array([
            giwri_domain::CanonicalJson::object_of_distinct_members(atom_members),
        ]);
        let nested_unknown = giwri_domain::CanonicalJson::object_of_distinct_members(body_members)
            .to_canonical_bytes();
        assert!(AdmissionDecisionRecord::decode(&nested_unknown).is_err());
    }

    #[test]
    fn codec_rejects_noncanonical_anchor_order_and_unknown_selector_kind() {
        let bytes = decision_record(id(RecordKind::ExecutionContinuation)).to_canonical_bytes();
        let parsed = giwri_domain::CanonicalJson::parse(&bytes).unwrap();
        let key = parsed
            .members()
            .unwrap()
            .iter()
            .find(|(name, _)| name == "key")
            .unwrap()
            .1
            .clone();
        let mut key_members = key.members().unwrap().to_vec();
        let (_, anchors) = key_members
            .iter_mut()
            .find(|(name, _)| name == "anchors")
            .unwrap();
        let reversed: Vec<CanonicalJson> = anchors.items().unwrap().iter().rev().cloned().collect();
        *anchors = giwri_domain::CanonicalJson::array(reversed);
        let key = giwri_domain::CanonicalJson::object_of_distinct_members(key_members);
        let mut body_members = parsed.members().unwrap().to_vec();
        let (_, stored_key) = body_members
            .iter_mut()
            .find(|(name, _)| name == "key")
            .unwrap();
        *stored_key = key;
        let reversed_anchors =
            giwri_domain::CanonicalJson::object_of_distinct_members(body_members)
                .to_canonical_bytes();
        assert!(AdmissionDecisionRecord::decode(&reversed_anchors).is_err());

        let alternative = parsed
            .members()
            .unwrap()
            .iter()
            .find(|(name, _)| name == "matched_alternative")
            .unwrap()
            .1
            .clone();
        let mut atom = alternative.items().unwrap()[0].members().unwrap().to_vec();
        let (_, kind) = atom.iter_mut().find(|(name, _)| name == "kind").unwrap();
        *kind = giwri_domain::CanonicalJson::string("future_selector");
        let atom = giwri_domain::CanonicalJson::object_of_distinct_members(atom);
        let mut body_members = parsed.members().unwrap().to_vec();
        let (_, alternatives) = body_members
            .iter_mut()
            .find(|(name, _)| name == "matched_alternative")
            .unwrap();
        *alternatives = giwri_domain::CanonicalJson::array([atom]);
        let unknown_selector =
            giwri_domain::CanonicalJson::object_of_distinct_members(body_members)
                .to_canonical_bytes();
        assert!(AdmissionDecisionRecord::decode(&unknown_selector).is_err());
    }

    #[test]
    fn decoded_semantic_body_equality_excludes_sibling_owner() {
        let source = decision_record(id(RecordKind::ExecutionContinuation));
        let make_sibling = |owner| {
            let semantics = AdmissionDecisionSemantics::new(
                source.semantics().key().clone(),
                owner,
                source.semantics().matched_alternative().to_vec(),
                source.semantics().evaluated_atoms().to_vec(),
            )
            .unwrap();
            AdmissionDecisionRecord::new(id(RecordKind::AdmissionDecision), semantics).unwrap()
        };
        let first = make_sibling(id(RecordKind::ExecutionContinuation));
        let sibling = make_sibling(id(RecordKind::ExecutionContinuation));
        let first = AdmissionDecisionRecord::decode(&first.to_canonical_bytes()).unwrap();
        let sibling = AdmissionDecisionRecord::decode(&sibling.to_canonical_bytes()).unwrap();
        assert_ne!(
            first.semantics().owner_continuation(),
            sibling.semantics().owner_continuation()
        );
        assert!(first.semantics().same_semantic_body_as(sibling.semantics()));
    }
}
