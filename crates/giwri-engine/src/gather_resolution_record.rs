//! The durable `GatherResolution`: the population one Gather observed, and
//! every member it observed it from.
//!
//! It is the fact a Gather's consumers anchor on and the population's
//! provenance manifest at once. The reference is one-way: the population does
//! not name it (`docs/mapped-expansion-runtime-semantics.md`, "Records").

use crate::AdmissionRecordKey;
use crate::GatherPopulation;
use crate::expansion_records::require_canonical;
use crate::gather_population::{decode_names, names_value, validate_names};
use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, decode_timestamp, member, parsed,
    record_identity, timestamp_value,
};
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::Name;
use std::collections::HashSet;

/// Where one member of a population was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatheredMember {
    /// Its `MappedOccurrence`.
    pub occurrence: RecordId,
    /// The Activation that ran it.
    pub activation: RecordId,
    /// The terminal fact that settled that Activation.
    pub settlement: RecordId,
}

impl GatheredMember {
    fn validate(&self) -> Result<(), RecordDecodeError> {
        validate_record_kind(self.occurrence, RecordKind::MappedOccurrence, "occurrence")?;
        validate_record_kind(self.activation, RecordKind::Activation, "activation")?;
        if matches!(
            self.settlement.kind(),
            RecordKind::ActivationResolution | RecordKind::TerminalDisposition
        ) {
            Ok(())
        } else {
            Err(BodyReader::wrong_shape(
                "settlement",
                "an ActivationResolution or TerminalDisposition",
            ))
        }
    }

    fn to_canonical_value(self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member(
                "activation",
                CanonicalJson::string(self.activation.to_string()),
            ),
            member(
                "occurrence",
                CanonicalJson::string(self.occurrence.to_string()),
            ),
            member(
                "settlement",
                CanonicalJson::string(self.settlement.to_string()),
            ),
        ])
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let id = |member: &str| reader.named(member, |text| text.parse::<RecordId>().ok());
        Ok(Self {
            occurrence: id("occurrence")?,
            activation: id("activation")?,
            settlement: id("settlement")?,
        })
    }
}

/// The parts of a new [`GatherResolutionRecord`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatherResolutionParts {
    /// The continuation writing it.
    pub owner: RecordId,
    /// Its causal key: the Gather, its visit path, and the expansion.
    pub key: AdmissionRecordKey,
    /// The canonical population.
    pub population: ContentDigest,
    /// The directory its consumers read.
    pub delivery: ContentDigest,
    /// The cohort outcomes that hold, sorted.
    pub outcomes: Vec<Name>,
    /// Every member, in the expansion's own order.
    pub members: Vec<GatheredMember>,
    /// When it was observed.
    pub observed_at: ObservationTimestamp,
}

/// One Gather's resolution over one expansion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatherResolutionRecord {
    id: RecordId,
    parts: GatherResolutionParts,
}

impl GatherResolutionRecord {
    /// Digest domain of the canonical body.
    pub const DOMAIN: DigestDomain = DigestDomain::GatherResolution;
    /// This family's layout version.
    pub const SCHEMA: i32 = 1;

    /// A new resolution.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families, a key not anchored on exactly
    /// one expansion, a repeated occurrence or Activation, digests of other
    /// domains, and outcomes that are not sorted and distinct.
    pub fn new(id: RecordId, parts: GatherResolutionParts) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::GatherResolution, "id")?;
        validate_record_kind(parts.owner, RecordKind::ExecutionContinuation, "owner")?;
        if !matches!(parts.key.anchors(), [one] if one.kind() == RecordKind::ExpansionInstance) {
            return Err(BodyReader::wrong_shape(
                "key.anchors",
                "the one expansion gathered",
            ));
        }
        if parts.population.domain() != GatherPopulation::DOMAIN
            || parts.delivery.domain() != DigestDomain::Tree
        {
            return Err(BodyReader::wrong_shape(
                "population",
                "a population and the tree it is delivered as",
            ));
        }
        validate_names(&parts.outcomes)?;
        let mut seen = HashSet::with_capacity(parts.members.len() * 2);
        for one in &parts.members {
            one.validate()?;
            if !seen.insert(one.occurrence) || !seen.insert(one.activation) {
                return Err(BodyReader::wrong_shape("members", "distinct members"));
            }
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
    pub const fn parts(&self) -> &GatherResolutionParts {
        &self.parts
    }

    /// The canonical body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let parts = &self.parts;
        body_with_schema(
            Self::SCHEMA,
            vec![
                member(
                    "delivery",
                    CanonicalJson::string(parts.delivery.to_string()),
                ),
                member("id", CanonicalJson::string(self.id.to_string())),
                member("key", parts.key.value()),
                member(
                    "members",
                    CanonicalJson::array(parts.members.iter().map(|one| one.to_canonical_value())),
                ),
                member("observed_at", timestamp_value(parts.observed_at)),
                member("outcomes", names_value(&parts.outcomes)),
                member("owner", CanonicalJson::string(parts.owner.to_string())),
                member(
                    "population",
                    CanonicalJson::string(parts.population.to_string()),
                ),
            ],
        )
    }

    /// Decode one canonical body.
    ///
    /// # Errors
    ///
    /// Refuses another schema, unknown or missing members, anything
    /// [`Self::new`] refuses, and non-canonical bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            Self::new(
                record_identity(reader, RecordKind::GatherResolution)?,
                GatherResolutionParts {
                    owner: typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                    key: reader.object("key", AdmissionRecordKey::decode)?,
                    population: reader.digest("population", GatherPopulation::DOMAIN)?,
                    delivery: reader.digest("delivery", DigestDomain::Tree)?,
                    outcomes: decode_names("outcomes", reader.required_member("outcomes")?)?,
                    members: reader
                        .array("members")?
                        .iter()
                        .map(|one| BodyReader::item("members", one, GatheredMember::decode))
                        .collect::<Result<_, _>>()?,
                    observed_at: reader.object("observed_at", decode_timestamp)?,
                },
            )
        })?;
        require_canonical(&record.to_canonical_bytes(), bytes)?;
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expansion_records::tests::refuses_any_damage;
    use giwri_domain::ClockQuality;

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn gathered(settlement: RecordKind) -> GatheredMember {
        GatheredMember {
            occurrence: id(RecordKind::MappedOccurrence),
            activation: id(RecordKind::Activation),
            settlement: id(settlement),
        }
    }

    fn key(anchor: RecordKind) -> AdmissionRecordKey {
        AdmissionRecordKey::new(
            id(RecordKind::ExecutionContinuation),
            name("results"),
            Vec::new(),
            vec![id(anchor)],
        )
        .unwrap()
    }

    fn parts() -> GatherResolutionParts {
        GatherResolutionParts {
            owner: id(RecordKind::ExecutionContinuation),
            key: key(RecordKind::ExpansionInstance),
            population: ContentDigest::compute(DigestDomain::GatherPopulation, b"p"),
            delivery: ContentDigest::compute(DigestDomain::Tree, b"t"),
            outcomes: vec![name("all"), name("some")],
            members: vec![
                gathered(RecordKind::ActivationResolution),
                gathered(RecordKind::TerminalDisposition),
            ],
            observed_at: ObservationTimestamp::new(7, ClockQuality::Synchronized),
        }
    }

    #[test]
    fn a_resolution_round_trips() {
        let record =
            GatherResolutionRecord::new(id(RecordKind::GatherResolution), parts()).unwrap();
        let bytes = record.to_canonical_bytes();
        let decoded = GatherResolutionRecord::decode(&bytes).unwrap();
        assert_eq!(decoded, record);
        assert_eq!(decoded.id(), record.id());
        assert_eq!(decoded.parts().members.len(), 2);
        let mut spaced = bytes;
        spaced.push(b' ');
        assert!(GatherResolutionRecord::decode(&spaced).is_err());
        refuses_any_damage(&record.to_canonical_bytes(), GatherResolutionRecord::decode);
    }

    #[test]
    fn a_resolution_that_contradicts_itself_is_refused() {
        let refused = |change: &dyn Fn(&mut GatherResolutionParts)| {
            let mut parts = parts();
            change(&mut parts);
            assert!(GatherResolutionRecord::new(id(RecordKind::GatherResolution), parts).is_err());
        };
        refused(&|parts| parts.key = key(RecordKind::Activation));
        refused(&|parts| parts.population = parts.delivery);
        refused(&|parts| parts.delivery = parts.population);
        refused(&|parts| parts.outcomes.reverse());
        refused(&|parts| parts.members[1].occurrence = parts.members[0].occurrence);
        refused(&|parts| parts.members[1].activation = parts.members[0].activation);
        refused(&|parts| parts.members[1].settlement = parts.members[0].activation);
        refused(&|parts| parts.owner = parts.members[0].activation);
        assert!(GatherResolutionRecord::new(id(RecordKind::Waking), parts()).is_err());
    }
}
