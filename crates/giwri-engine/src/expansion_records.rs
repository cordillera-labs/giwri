//! The durable facts of one expansion visit: its `ExpansionInstance`, and one
//! `MappedOccurrence` for every member.
//!
//! All of them become authoritative in one transaction before any member is
//! admitted (`docs/mapped-expansion-runtime-semantics.md`), so a resumed run
//! reads the membership back and never decides it twice.

use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, decode_timestamp, member, parsed,
    record_identity, timestamp_value,
};
use crate::{AdmissionRecordKey, DispositionDetail};
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
};

/// What one visit of an expansion site decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpansionResult {
    /// The occurrences, one per element, in the collection's order.
    Resolved(Vec<RecordId>),
    /// Why the collection has no membership.
    Failed(DispositionDetail),
}

/// The parts of a new [`ExpansionInstanceRecord`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpansionInstanceParts {
    /// The continuation writing it.
    pub owner: RecordId,
    /// Its causal key: the site, its visit path, and the fact that settled
    /// its collection.
    pub key: AdmissionRecordKey,
    /// The preserved collection it read.
    pub collection: ContentDigest,
    /// The record that made that value authoritative.
    pub provenance: RecordId,
    /// What it decided.
    pub result: ExpansionResult,
    /// When it was decided, as an observation only.
    pub observed_at: ObservationTimestamp,
}

/// One visit of an expansion site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpansionInstanceRecord {
    id: RecordId,
    parts: ExpansionInstanceParts,
}

impl ExpansionInstanceRecord {
    /// Digest domain of the canonical body.
    pub const DOMAIN: DigestDomain = DigestDomain::ExpansionInstance;
    /// This family's layout version.
    pub const SCHEMA: i32 = 1;

    /// A new instance.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families, a repeated occurrence, a
    /// collection that is not one, a key without exactly one anchor, and a
    /// failure only an Activation can end with.
    pub fn new(id: RecordId, parts: ExpansionInstanceParts) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::ExpansionInstance, "id")?;
        validate_record_kind(parts.owner, RecordKind::ExecutionContinuation, "owner")?;
        if parts.key.anchors().len() != 1 {
            return Err(BodyReader::wrong_shape(
                "key.anchors",
                "the one fact that settled the collection",
            ));
        }
        if parts.collection.domain() != DigestDomain::CollectionValue {
            return Err(BodyReader::wrong_shape("collection", "a collection value"));
        }
        match &parts.result {
            ExpansionResult::Resolved(occurrences) => {
                let mut seen = std::collections::HashSet::with_capacity(occurrences.len());
                for occurrence in occurrences {
                    validate_record_kind(*occurrence, RecordKind::MappedOccurrence, "occurrences")?;
                    if !seen.insert(*occurrence) {
                        return Err(BodyReader::wrong_shape(
                            "occurrences",
                            "distinct MappedOccurrence identities",
                        ));
                    }
                }
            }
            ExpansionResult::Failed(detail) if !detail.code().is_of_expansion_site() => {
                return Err(BodyReader::wrong_shape(
                    "failure",
                    "a detail an expansion site ends with",
                ));
            }
            ExpansionResult::Failed(_) => {}
        }
        Ok(Self { id, parts })
    }

    /// The record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// Everything it states.
    #[must_use]
    pub const fn parts(&self) -> &ExpansionInstanceParts {
        &self.parts
    }

    /// The occurrences, or `None` when the site failed.
    #[must_use]
    pub fn occurrences(&self) -> Option<&[RecordId]> {
        match &self.parts.result {
            ExpansionResult::Resolved(occurrences) => Some(occurrences),
            ExpansionResult::Failed(_) => None,
        }
    }

    /// The failure, or `None` when the site resolved.
    #[must_use]
    pub const fn failure(&self) -> Option<&DispositionDetail> {
        match &self.parts.result {
            ExpansionResult::Resolved(_) => None,
            ExpansionResult::Failed(detail) => Some(detail),
        }
    }

    /// The canonical body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let parts = &self.parts;
        body_with_schema(
            Self::SCHEMA,
            vec![
                member(
                    "collection",
                    CanonicalJson::string(parts.collection.to_string()),
                ),
                member(
                    "failure",
                    self.failure()
                        .map_or_else(CanonicalJson::null, DispositionDetail::to_canonical_value),
                ),
                member("id", CanonicalJson::string(self.id.to_string())),
                member("key", parts.key.value()),
                member("observed_at", timestamp_value(parts.observed_at)),
                member(
                    "occurrences",
                    self.occurrences()
                        .map_or_else(CanonicalJson::null, |occurrences| {
                            CanonicalJson::array(
                                occurrences
                                    .iter()
                                    .map(|id| CanonicalJson::string(id.to_string())),
                            )
                        }),
                ),
                member("owner", CanonicalJson::string(parts.owner.to_string())),
                member(
                    "provenance",
                    CanonicalJson::string(parts.provenance.to_string()),
                ),
            ],
        )
    }

    /// Decode one canonical body.
    ///
    /// # Errors
    ///
    /// Refuses another schema, unknown or missing members, a body stating both
    /// results or neither, anything [`Self::new`] refuses, and non-canonical
    /// bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            let null = CanonicalJson::null();
            let failure = reader.required_member("failure")?;
            let occurrences = reader.required_member("occurrences")?;
            let result = match (occurrences.items(), *failure == null) {
                (Some(occurrences), true) => ExpansionResult::Resolved(
                    occurrences
                        .iter()
                        .map(|id| id.text().and_then(|text| text.parse().ok()))
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(|| {
                            BodyReader::wrong_shape("occurrences", "record identities")
                        })?,
                ),
                (None, false) if *occurrences == null => {
                    ExpansionResult::Failed(DispositionDetail::decode("failure", failure)?)
                }
                _ => {
                    return Err(BodyReader::wrong_shape(
                        "occurrences",
                        "occurrences or a failure, never both",
                    ));
                }
            };
            Self::new(
                record_identity(reader, RecordKind::ExpansionInstance)?,
                ExpansionInstanceParts {
                    owner: typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                    key: reader.object("key", AdmissionRecordKey::decode)?,
                    collection: reader.digest("collection", DigestDomain::CollectionValue)?,
                    provenance: reader.named("provenance", |text| text.parse().ok())?,
                    result,
                    observed_at: reader.object("observed_at", decode_timestamp)?,
                },
            )
        })?;
        require_canonical(&record.to_canonical_bytes(), bytes)?;
        Ok(record)
    }
}

/// One member of one expansion visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedOccurrenceRecord {
    id: RecordId,
    owner: RecordId,
    expansion: RecordId,
    ordinal: u32,
    key: String,
}

impl MappedOccurrenceRecord {
    /// Digest domain of the canonical body.
    pub const DOMAIN: DigestDomain = DigestDomain::MappedOccurrence;
    /// This family's layout version.
    pub const SCHEMA: i32 = 1;

    /// Element `ordinal` of `expansion`'s collection, under its mapped key.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families.
    pub fn new(
        id: RecordId,
        owner: RecordId,
        expansion: RecordId,
        ordinal: u32,
        key: String,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::MappedOccurrence, "id")?;
        validate_record_kind(owner, RecordKind::ExecutionContinuation, "owner")?;
        validate_record_kind(expansion, RecordKind::ExpansionInstance, "expansion")?;
        Ok(Self {
            id,
            owner,
            expansion,
            ordinal,
            key,
        })
    }

    /// The record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that wrote it, with its expansion.
    #[must_use]
    pub const fn owner(&self) -> RecordId {
        self.owner
    }

    /// The `ExpansionInstance` it belongs to.
    #[must_use]
    pub const fn expansion(&self) -> RecordId {
        self.expansion
    }

    /// Its element's zero-based place in the preserved collection.
    #[must_use]
    pub const fn ordinal(&self) -> u32 {
        self.ordinal
    }

    /// Its mapped key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The canonical body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body_with_schema(
            Self::SCHEMA,
            vec![
                member(
                    "expansion",
                    CanonicalJson::string(self.expansion.to_string()),
                ),
                member("id", CanonicalJson::string(self.id.to_string())),
                member("key", CanonicalJson::string(&self.key)),
                member(
                    "ordinal",
                    CanonicalJson::saturating_integer(i128::from(self.ordinal)),
                ),
                member("owner", CanonicalJson::string(self.owner.to_string())),
            ],
        )
    }

    /// Decode one canonical body.
    ///
    /// # Errors
    ///
    /// Refuses another schema, unknown or missing members, wrong families, an
    /// ordinal outside the encoder's range, and non-canonical bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            Self::new(
                record_identity(reader, RecordKind::MappedOccurrence)?,
                typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                typed_reference(reader, "expansion", RecordKind::ExpansionInstance)?,
                u32::try_from(reader.integral("ordinal")?)
                    .map_err(|_| BodyReader::wrong_shape("ordinal", "an element's place"))?,
                reader.text("key")?.to_owned(),
            )
        })?;
        require_canonical(&record.to_canonical_bytes(), bytes)?;
        Ok(record)
    }
}

pub(crate) fn require_canonical(encoded: &[u8], read: &[u8]) -> Result<(), RecordDecodeError> {
    if encoded == read {
        Ok(())
    } else {
        Err(BodyReader::wrong_shape("body", "canonical bytes"))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use giwri_domain::ClockQuality;
    use giwri_grammar::Name;

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    /// `value` once per value it holds, with that one replaced by
    /// `[true]`, which no member of these records may be. An `item` may be any JSON.
    fn damaged(value: &CanonicalJson) -> Vec<CanonicalJson> {
        let mut all = vec![CanonicalJson::parse(b"[true]").unwrap()];
        for (at, (name, member)) in value.members().into_iter().flatten().enumerate() {
            for changed in damaged(member).into_iter().filter(|_| name != "item") {
                let mut members = value.members().unwrap().to_vec();
                members[at].1 = changed;
                all.push(CanonicalJson::object(members).unwrap());
            }
        }
        for (at, item) in value.items().into_iter().flatten().enumerate() {
            for changed in damaged(item) {
                let mut items = value.items().unwrap().to_vec();
                items[at] = changed;
                all.push(CanonicalJson::array(items));
            }
        }
        all
    }

    /// Asserts that `decode` accepts `bytes` and refuses them with any one
    /// value damaged.
    pub(crate) fn refuses_any_damage<T>(
        bytes: &[u8],
        decode: fn(&[u8]) -> Result<T, RecordDecodeError>,
    ) {
        assert!(decode(bytes).is_ok());
        for changed in damaged(&CanonicalJson::parse(bytes).unwrap()) {
            let changed = changed.to_canonical_bytes();
            assert!(
                decode(&changed).is_err(),
                "{}",
                String::from_utf8_lossy(&changed)
            );
        }
    }

    fn parts(result: ExpansionResult) -> ExpansionInstanceParts {
        let producer = id(RecordKind::Activation);
        ExpansionInstanceParts {
            owner: id(RecordKind::ExecutionContinuation),
            key: AdmissionRecordKey::new(
                id(RecordKind::ExecutionContinuation),
                Name::new("reviews").unwrap(),
                vec![id(RecordKind::LoopVisit)],
                vec![producer],
            )
            .unwrap(),
            collection: ContentDigest::compute(DigestDomain::CollectionValue, b"[]"),
            provenance: id(RecordKind::ActivationResolution),
            result,
            observed_at: ObservationTimestamp::new(7, ClockQuality::Unknown),
        }
    }

    fn instance(result: ExpansionResult) -> Result<ExpansionInstanceRecord, RecordDecodeError> {
        ExpansionInstanceRecord::new(id(RecordKind::ExpansionInstance), parts(result))
    }

    #[test]
    fn an_instance_round_trips_with_its_members_or_its_failure() {
        let occurrences = vec![
            id(RecordKind::MappedOccurrence),
            id(RecordKind::MappedOccurrence),
        ];
        for result in [
            ExpansionResult::Resolved(occurrences.clone()),
            ExpansionResult::Resolved(Vec::new()),
            ExpansionResult::Failed(DispositionDetail::mapped_key_duplicate(4)),
        ] {
            let record = instance(result.clone()).unwrap();
            let decoded = ExpansionInstanceRecord::decode(&record.to_canonical_bytes()).unwrap();
            assert_eq!(decoded, record);
            assert_eq!(decoded.id(), record.id());
            assert_eq!(decoded.parts().result, result);
            assert_eq!(decoded.occurrences().is_some(), decoded.failure().is_none());
            refuses_any_damage(
                &record.to_canonical_bytes(),
                ExpansionInstanceRecord::decode,
            );
        }
    }

    #[test]
    fn an_instance_that_contradicts_itself_is_refused() {
        let one = id(RecordKind::MappedOccurrence);
        assert!(instance(ExpansionResult::Resolved(vec![one, one])).is_err());
        assert!(instance(ExpansionResult::Resolved(vec![id(RecordKind::Waking)])).is_err());
        assert!(instance(ExpansionResult::Failed(DispositionDetail::timeout())).is_err());
        let mut no_anchor = parts(ExpansionResult::Resolved(Vec::new()));
        no_anchor.key = AdmissionRecordKey::new(
            no_anchor.owner,
            no_anchor.key.consumer().clone(),
            Vec::new(),
            Vec::new(),
        )
        .unwrap();
        let fresh = || id(RecordKind::ExpansionInstance);
        assert!(ExpansionInstanceRecord::new(fresh(), no_anchor).is_err());
        let mut not_a_collection = parts(ExpansionResult::Resolved(Vec::new()));
        not_a_collection.collection = ContentDigest::compute(DigestDomain::JsonValue, b"[]");
        assert!(ExpansionInstanceRecord::new(fresh(), not_a_collection).is_err());

        let resolved = instance(ExpansionResult::Resolved(vec![one])).unwrap();
        let text = String::from_utf8(resolved.to_canonical_bytes()).unwrap();
        let listed = format!(r#""occurrences":["{one}"]"#);
        let failure =
            r#""failure":{"code":"mapped_key_invalid","terminal_evidence":{"element":0}}"#;
        for (from, to) in [
            (listed.as_str(), r#""occurrences":null"#),
            (listed.as_str(), r#""occurrences":[7]"#),
            (listed.as_str(), r#""occurrences":7"#),
            (r#""failure":null"#, failure),
            (r#""schema":1"#, r#""schema":2"#),
            (r#""schema":1"#, r#""schema":1 "#),
        ] {
            let changed = text.replacen(from, to, 1);
            assert_ne!(changed, text, "{from}");
            assert!(
                ExpansionInstanceRecord::decode(changed.as_bytes()).is_err(),
                "{to}"
            );
        }
    }

    #[test]
    fn an_occurrence_round_trips_and_refuses_other_families() {
        let (owner, expansion) = (
            id(RecordKind::ExecutionContinuation),
            id(RecordKind::ExpansionInstance),
        );
        let record = MappedOccurrenceRecord::new(
            id(RecordKind::MappedOccurrence),
            owner,
            expansion,
            3,
            "api/\u{e9}".to_owned(),
        )
        .unwrap();
        let decoded = MappedOccurrenceRecord::decode(&record.to_canonical_bytes()).unwrap();
        assert_eq!(decoded, record);
        assert_eq!(
            (decoded.id(), decoded.owner(), decoded.expansion()),
            (record.id(), owner, expansion)
        );
        assert_eq!((decoded.ordinal(), decoded.key()), (3, "api/\u{e9}"));
        refuses_any_damage(&record.to_canonical_bytes(), MappedOccurrenceRecord::decode);
        let key = String::new;
        let fresh = || id(RecordKind::MappedOccurrence);
        assert!(MappedOccurrenceRecord::new(fresh(), expansion, expansion, 0, key()).is_err());
        assert!(MappedOccurrenceRecord::new(fresh(), owner, owner, 0, key()).is_err());
        assert!(MappedOccurrenceRecord::new(owner, owner, expansion, 0, key()).is_err());
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let negative = text.replace(r#""ordinal":3"#, r#""ordinal":-1"#);
        assert!(MappedOccurrenceRecord::decode(negative.as_bytes()).is_err());
    }
}
