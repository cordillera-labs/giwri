//! The durable fact that a loop's final visit requested another visit.
//!
//! This codec records the loop identity, final `LoopVisit`, stable scope
//! continuation, and continuation that wrote the fact. It does not attempt to
//! establish the causal frontier of the `again` decision, verify the
//! referenced visit, or verify the continuation's lineage. Those are
//! cross-record recovery checks and remain fail-closed until their owner and
//! recovery rules are implemented.

use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, member, parsed, record_identity,
};
use giwri_domain::{CanonicalJson, DigestDomain, RecordId, RecordKind};
use giwri_grammar::Name;

/// One bounded-loop budget exhaustion fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExhaustionRecord {
    id: RecordId,
    /// The continuation that wrote this fact; it may differ from the stable
    /// scope continuation after resume.
    continuation: RecordId,
    /// The first continuation in the loop lineage, retained across resume.
    scope_continuation: RecordId,
    loop_entry: Name,
    /// The visit whose `again` decision held at the final budget boundary.
    final_visit: RecordId,
    /// Schema 2: the decision-point facts the `again` alternative held on,
    /// in canonical order. Empty only for a schema-1 body, which no runtime
    /// writes: without them the fact has no causal predecessors to walk.
    anchors: Vec<RecordId>,
}

impl ExhaustionRecord {
    /// Digest domain for canonical `Exhaustion` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::Exhaustion;
    /// This family's first, anchor-free canonical body schema.
    pub const SCHEMA: i32 = 1;
    /// The layout the consumer-declared runtime writes: schema 1 plus the
    /// decision-point anchor facts.
    pub const SCHEMA_WITH_ANCHORS: i32 = 2;

    /// Creates an exhaustion fact from its local identity and typed references.
    ///
    /// This constructor validates record families only. Recovery must verify
    /// that `final_visit` belongs to `loop_entry`, is final, and is in the
    /// stated scope-continuation lineage, and must establish the decision
    /// evidence that made the loop's `again` alternative hold.
    ///
    /// # Errors
    ///
    /// Refuses an identity or reference whose record family is incorrect.
    pub fn new(
        id: RecordId,
        continuation: RecordId,
        scope_continuation: RecordId,
        loop_entry: Name,
        final_visit: RecordId,
    ) -> Result<Self, RecordDecodeError> {
        let record = Self {
            id,
            continuation,
            scope_continuation,
            loop_entry,
            final_visit,
            anchors: Vec::new(),
        };
        record.validate()?;
        Ok(record)
    }

    /// The same fact with the decision-point facts its `again` alternative
    /// held on, as schema 2.
    ///
    /// # Errors
    ///
    /// Refuses an empty or repeated anchor set, or an anchor that is not an
    /// `Activation`, `GroupResult`, `Exhaustion`, `ExpansionInstance`, or
    /// `GatherResolution` fact.
    pub fn with_decision_point(
        mut self,
        mut anchors: Vec<RecordId>,
    ) -> Result<Self, RecordDecodeError> {
        anchors.sort_by_key(ToString::to_string);
        self.anchors = anchors;
        self.validate_anchors()?;
        Ok(self)
    }

    /// The decision-point facts, in canonical order; empty for schema 1.
    #[must_use]
    pub fn anchors(&self) -> &[RecordId] {
        &self.anchors
    }

    fn validate_anchors(&self) -> Result<(), RecordDecodeError> {
        if self.anchors.is_empty()
            || self.anchors.windows(2).any(|pair| pair[0] == pair[1])
            || self.anchors.iter().any(|anchor| {
                !matches!(
                    anchor.kind(),
                    RecordKind::Activation
                        | RecordKind::GroupResult
                        | RecordKind::Exhaustion
                        | RecordKind::ExpansionInstance
                        | RecordKind::GatherResolution
                )
            })
        {
            return Err(BodyReader::wrong_shape(
                "anchors",
                "distinct decision-point facts in canonical order",
            ));
        }
        Ok(())
    }

    /// The record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that wrote this fact.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The stable first continuation in the loop's scope.
    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    /// The bounded-loop entry whose budget was exhausted.
    #[must_use]
    pub const fn loop_entry(&self) -> &Name {
        &self.loop_entry
    }

    /// The final visit whose `again` alternative held.
    #[must_use]
    pub const fn final_visit(&self) -> RecordId {
        self.final_visit
    }

    /// Encodes this family's closed canonical V1 body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member(
                "continuation",
                CanonicalJson::string(self.continuation.to_string()),
            ),
            member(
                "final_visit",
                CanonicalJson::string(self.final_visit.to_string()),
            ),
            member("id", CanonicalJson::string(self.id.to_string())),
            member(
                "loop_entry",
                CanonicalJson::string(self.loop_entry.as_str()),
            ),
            member(
                "scope_continuation",
                CanonicalJson::string(self.scope_continuation.to_string()),
            ),
        ];
        if self.anchors.is_empty() {
            return body_with_schema(Self::SCHEMA, members);
        }
        members.push(member(
            "anchors",
            CanonicalJson::array(
                self.anchors
                    .iter()
                    .map(|anchor| CanonicalJson::string(anchor.to_string())),
            ),
        ));
        body_with_schema(Self::SCHEMA_WITH_ANCHORS, members)
    }

    /// Decodes one complete, canonical, closed `Exhaustion` V1 body.
    ///
    /// # Errors
    ///
    /// Refuses malformed/noncanonical bytes, unknown fields, unsupported
    /// schemas, and references from the wrong record families.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let anchored = value.members().is_some_and(|members| {
            members.iter().any(|(name, schema)| {
                name == "schema" && schema.integral() == Some(i64::from(Self::SCHEMA_WITH_ANCHORS))
            })
        });
        let schema = if anchored {
            Self::SCHEMA_WITH_ANCHORS
        } else {
            Self::SCHEMA
        };
        let record = BodyReader::of_record_schema(&value, schema, |reader| {
            let anchors = if anchored {
                reader
                    .array("anchors")?
                    .iter()
                    .map(|anchor| {
                        anchor
                            .text()
                            .and_then(|text| text.parse::<RecordId>().ok())
                            .ok_or_else(|| BodyReader::wrong_shape("anchors", "record identities"))
                    })
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                Vec::new()
            };
            Ok(Self {
                anchors,
                id: record_identity(reader, RecordKind::Exhaustion)?,
                continuation: typed_reference(
                    reader,
                    "continuation",
                    RecordKind::ExecutionContinuation,
                )?,
                scope_continuation: typed_reference(
                    reader,
                    "scope_continuation",
                    RecordKind::ExecutionContinuation,
                )?,
                loop_entry: reader.named("loop_entry", |text| text.parse::<Name>().ok())?,
                final_visit: typed_reference(reader, "final_visit", RecordKind::LoopVisit)?,
            })
        })?;
        record.validate()?;
        if anchored {
            record.validate_anchors()?;
        }
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape("exhaustion", "canonical V1 bytes"));
        }
        Ok(record)
    }

    fn validate(&self) -> Result<(), RecordDecodeError> {
        validate_record_kind(self.id, RecordKind::Exhaustion, "id")?;
        validate_record_kind(
            self.continuation,
            RecordKind::ExecutionContinuation,
            "continuation",
        )?;
        validate_record_kind(
            self.scope_continuation,
            RecordKind::ExecutionContinuation,
            "scope_continuation",
        )?;
        validate_record_kind(self.final_visit, RecordKind::LoopVisit, "final_visit")
    }
}

#[cfg(test)]
mod anchored_tests {
    use super::*;

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn plain() -> ExhaustionRecord {
        ExhaustionRecord::new(
            id(RecordKind::Exhaustion),
            id(RecordKind::ExecutionContinuation),
            id(RecordKind::ExecutionContinuation),
            Name::new("attempt").unwrap(),
            id(RecordKind::LoopVisit),
        )
        .unwrap()
    }

    #[test]
    fn an_anchored_exhaustion_round_trips_as_schema_two() {
        let anchors = vec![
            id(RecordKind::Activation),
            id(RecordKind::GroupResult),
            id(RecordKind::Exhaustion),
            id(RecordKind::ExpansionInstance),
            id(RecordKind::GatherResolution),
        ];
        let record = plain().with_decision_point(anchors.clone()).unwrap();
        let bytes = record.to_canonical_bytes();
        assert!(
            String::from_utf8(bytes.clone())
                .unwrap()
                .contains("\"schema\":2")
        );
        let decoded = ExhaustionRecord::decode(&bytes).unwrap();
        assert_eq!(decoded, record);
        let mut sorted = anchors;
        sorted.sort_by_key(ToString::to_string);
        assert_eq!(decoded.anchors(), sorted.as_slice());
        assert_eq!(plain().anchors(), &[] as &[RecordId]);
    }

    #[test]
    fn a_malformed_decision_point_is_refused() {
        let fact = id(RecordKind::Activation);
        assert!(plain().with_decision_point(Vec::new()).is_err());
        assert!(plain().with_decision_point(vec![fact, fact]).is_err());
        assert!(
            plain()
                .with_decision_point(vec![id(RecordKind::LoopVisit)])
                .is_err()
        );
        let record = plain().with_decision_point(vec![fact]).unwrap();
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let empty = text.replace(&format!("[\"{fact}\"]"), "[]");
        assert!(ExhaustionRecord::decode(empty.as_bytes()).is_err());
        let unreadable = text.replace(&format!("[\"{fact}\"]"), "[7]");
        assert!(ExhaustionRecord::decode(unreadable.as_bytes()).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{CanonicalJson, DigestDomain, RecordId, RecordKind};
    use giwri_grammar::Name;

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn valid_record() -> ExhaustionRecord {
        ExhaustionRecord::new(
            id(RecordKind::Exhaustion),
            id(RecordKind::ExecutionContinuation),
            id(RecordKind::ExecutionContinuation),
            Name::new("review").unwrap(),
            id(RecordKind::LoopVisit),
        )
        .unwrap()
    }

    #[test]
    fn exhaustion_codec_round_trips_owner_scope_and_final_visit() {
        let record = valid_record();
        assert_eq!(ExhaustionRecord::DOMAIN, DigestDomain::Exhaustion);
        assert_eq!(ExhaustionRecord::SCHEMA, 1);

        let decoded = ExhaustionRecord::decode(&record.to_canonical_bytes()).unwrap();
        assert_eq!(decoded, record);
        assert_eq!(decoded.id().kind(), RecordKind::Exhaustion);
        assert_eq!(
            decoded.continuation().kind(),
            RecordKind::ExecutionContinuation
        );
        assert_ne!(decoded.continuation(), decoded.scope_continuation());
        assert_eq!(
            decoded.scope_continuation().kind(),
            RecordKind::ExecutionContinuation
        );
        assert_eq!(decoded.final_visit().kind(), RecordKind::LoopVisit);
        assert_eq!(decoded.loop_entry().as_str(), "review");
    }

    #[test]
    fn exhaustion_constructor_refuses_wrong_record_families() {
        let loop_entry = Name::new("review").unwrap();
        assert!(
            ExhaustionRecord::new(
                id(RecordKind::Activation),
                id(RecordKind::ExecutionContinuation),
                id(RecordKind::ExecutionContinuation),
                loop_entry.clone(),
                id(RecordKind::LoopVisit),
            )
            .is_err()
        );
        assert!(
            ExhaustionRecord::new(
                id(RecordKind::Exhaustion),
                id(RecordKind::Activation),
                id(RecordKind::ExecutionContinuation),
                loop_entry.clone(),
                id(RecordKind::LoopVisit),
            )
            .is_err()
        );
        assert!(
            ExhaustionRecord::new(
                id(RecordKind::Exhaustion),
                id(RecordKind::ExecutionContinuation),
                id(RecordKind::ExecutionContinuation),
                loop_entry,
                id(RecordKind::Activation),
            )
            .is_err()
        );
    }

    #[test]
    fn exhaustion_decoder_refuses_wrong_reference_family() {
        let record = valid_record();
        let parsed = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
        let mut members = parsed.members().unwrap().to_vec();
        let (_, final_visit) = members
            .iter_mut()
            .find(|(name, _)| name == "final_visit")
            .unwrap();
        *final_visit = CanonicalJson::string(id(RecordKind::Activation).to_string());
        let malformed = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(ExhaustionRecord::decode(&malformed).is_err());
    }

    #[test]
    fn every_continuation_reference_is_checked_for_its_family() {
        let record = valid_record();
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let foreign = id(RecordKind::Activation).to_string();
        for member in ["continuation", "scope_continuation"] {
            let value = if member == "continuation" {
                record.continuation()
            } else {
                record.scope_continuation()
            };
            let changed = text.replacen(
                &format!("\"{member}\":\"{value}\""),
                &format!("\"{member}\":\"{foreign}\""),
                1,
            );
            assert_ne!(changed, text, "{member}");
            assert!(
                ExhaustionRecord::decode(changed.as_bytes()).is_err(),
                "{member}"
            );
        }
        assert!(
            ExhaustionRecord::new(
                id(RecordKind::Exhaustion),
                id(RecordKind::ExecutionContinuation),
                id(RecordKind::Activation),
                Name::new("review").unwrap(),
                id(RecordKind::LoopVisit),
            )
            .is_err()
        );
    }

    #[test]
    fn exhaustion_decoder_refuses_unknown_fields_from_a_valid_body() {
        let record = valid_record();
        let parsed = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
        let mut members = parsed.members().unwrap().to_vec();
        members.push(("future_field".into(), CanonicalJson::null()));
        let with_unknown = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(ExhaustionRecord::decode(&with_unknown).is_err());
    }

    #[test]
    fn exhaustion_decoder_refuses_unsupported_schema_and_noncanonical_bytes() {
        let record = valid_record();
        let parsed = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
        let mut members = parsed.members().unwrap().to_vec();
        let (_, schema) = members
            .iter_mut()
            .find(|(name, _)| name == "schema")
            .unwrap();
        *schema = CanonicalJson::integer(2);
        let unsupported = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(ExhaustionRecord::decode(&unsupported).is_err());

        let canonical = record.to_canonical_bytes();
        let noncanonical = [b" ".as_slice(), canonical.as_slice()].concat();
        assert!(ExhaustionRecord::decode(&noncanonical).is_err());
    }
}
