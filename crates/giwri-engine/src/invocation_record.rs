//! The independently timestamped, durable invocation-value fact admitted
//! with a root continuation before any entry Activation is eligible.

use crate::provenance::{EffectiveArgumentReference, decode_effective_arguments};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, current_timestamp, decode_timestamp, member,
    parsed, record_identity, timestamp_value,
};
use crate::{EffectiveConfigurationSnapshot, ExecutionContinuationRecord, GraphInstanceRecord};
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_grammar::Name;

/// One frozen set of effective named invocation values, including whether each
/// came from the caller or a pinned default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvocationValuesRecord {
    id: RecordId,
    graph_instance: RecordId,
    continuation: RecordId,
    effective_configuration: ContentDigest,
    entries: Vec<Name>,
    arguments: Vec<EffectiveArgumentReference>,
    observed_at: ObservationTimestamp,
}

impl InvocationValuesRecord {
    pub const DOMAIN: DigestDomain = DigestDomain::InvocationValues;
    pub const SCHEMA: i32 = 1;

    /// Construct the root's invocation fact from the exact configuration it
    /// will name; no caller can supply a second value list to disagree with it.
    ///
    /// # Errors
    ///
    /// Refuses a non-invocation ID, non-root continuation, mismatched root
    /// identities or configuration, or a legacy configuration with no typed
    /// invocation contract.
    pub fn new(
        id: RecordId,
        instance: &GraphInstanceRecord,
        continuation: &ExecutionContinuationRecord,
        configuration: &EffectiveConfigurationSnapshot,
    ) -> Result<Self, RecordDecodeError> {
        if id.kind() != RecordKind::InvocationValues
            || continuation.parent().is_some()
            || continuation.frontier().is_some()
            || continuation.graph_instance() != instance.id()
            || configuration.digest() != instance.effective_configuration()
        {
            return Err(BodyReader::wrong_shape(
                "invocation_values",
                "a root invocation tied to one GraphInstance configuration",
            ));
        }
        let arguments = configuration
            .arguments()
            .ok_or_else(|| BodyReader::wrong_shape("arguments", "a V2 effective configuration"))?;
        Ok(Self {
            id,
            graph_instance: instance.id(),
            continuation: continuation.id(),
            effective_configuration: configuration.digest(),
            entries: configuration.entries().to_vec(),
            arguments: arguments.to_vec(),
            observed_at: current_timestamp(),
        })
    }

    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    #[must_use]
    pub const fn graph_instance(&self) -> RecordId {
        self.graph_instance
    }

    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    #[must_use]
    pub const fn effective_configuration(&self) -> ContentDigest {
        self.effective_configuration
    }

    #[must_use]
    pub fn entries(&self) -> &[Name] {
        &self.entries
    }

    #[must_use]
    pub fn arguments(&self) -> &[EffectiveArgumentReference] {
        &self.arguments
    }

    #[must_use]
    pub const fn observed_at(&self) -> ObservationTimestamp {
        self.observed_at
    }

    /// Whether this record restates exactly the pinned V2 configuration.
    #[must_use]
    pub fn matches_configuration(&self, configuration: &EffectiveConfigurationSnapshot) -> bool {
        self.effective_configuration == configuration.digest()
            && self.entries == configuration.entries()
            && configuration.arguments() == Some(self.arguments.as_slice())
    }

    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body_with_schema(
            Self::SCHEMA,
            vec![
                member("id", CanonicalJson::string(self.id.to_string())),
                member(
                    "graph_instance",
                    CanonicalJson::string(self.graph_instance.to_string()),
                ),
                member(
                    "continuation",
                    CanonicalJson::string(self.continuation.to_string()),
                ),
                member(
                    "effective_configuration",
                    CanonicalJson::string(self.effective_configuration.to_string()),
                ),
                member(
                    "entries",
                    CanonicalJson::array(
                        self.entries
                            .iter()
                            .map(|name| CanonicalJson::string(name.as_str())),
                    ),
                ),
                member(
                    "arguments",
                    CanonicalJson::array(
                        self.arguments
                            .iter()
                            .map(EffectiveArgumentReference::to_canonical_value),
                    ),
                ),
                member("observed_at", timestamp_value(self.observed_at)),
            ],
        )
    }

    /// Decode one complete, closed V1 body without deriving order from its
    /// UUID or timestamp.
    ///
    /// # Errors
    ///
    /// Refuses malformed or noncanonical facts, wrong identity families,
    /// wrong digest domains, duplicate/unsorted names, and unknown members.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            let id = record_identity(reader, RecordKind::InvocationValues)?;
            let graph_instance = reader.named("graph_instance", |text| {
                text.parse::<RecordId>()
                    .ok()
                    .filter(|id| id.kind() == RecordKind::GraphInstance)
            })?;
            let continuation = reader.named("continuation", |text| {
                text.parse::<RecordId>()
                    .ok()
                    .filter(|id| id.kind() == RecordKind::ExecutionContinuation)
            })?;
            let effective_configuration = reader.digest(
                "effective_configuration",
                DigestDomain::EffectiveConfiguration,
            )?;
            let entries = reader
                .array("entries")?
                .iter()
                .map(|value| {
                    value
                        .text()
                        .and_then(|text| Name::new(text).ok())
                        .ok_or_else(|| BodyReader::wrong_shape("entries", "an array of names"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let arguments = decode_effective_arguments(reader)?;
            let observed_at = reader.object("observed_at", decode_timestamp)?;
            Ok(Self {
                id,
                graph_instance,
                continuation,
                effective_configuration,
                entries,
                arguments,
                observed_at,
            })
        })?;
        if record.entries.windows(2).any(|pair| pair[0] >= pair[1])
            || record
                .arguments
                .windows(2)
                .any(|pair| pair[0].name() >= pair[1].name())
        {
            return Err(BodyReader::wrong_shape(
                "entries/arguments",
                "sorted unique names",
            ));
        }
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "invocation_values",
                "canonical V1 bytes",
            ));
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArgumentDeclaration, EntrySelectionSource, InvocationValues};
    use giwri_domain::ClockQuality;
    use std::collections::BTreeMap;

    #[test]
    fn root_invocation_fact_round_trips_and_matches_pinned_configuration() {
        let values = InvocationValues::resolve(
            &BTreeMap::from([(
                Name::new("tier").unwrap(),
                ArgumentDeclaration::new(None, Some(CanonicalJson::string("mid"))).unwrap(),
            )]),
            &BTreeMap::new(),
        )
        .unwrap();
        let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
            &[],
            EntrySelectionSource::AutomaticSoleEntry,
            &values,
        );
        let tree = ContentDigest::compute(DigestDomain::Tree, b"tree");
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            ContentDigest::compute(DigestDomain::DefinitionText, b"ritual"),
            ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
            None,
            None,
            ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
            configuration.digest(),
            RecordId::generate(RecordKind::Capture),
            tree,
            crate::GraphInstanceSource::ExternalLocalPath("/outside/ritual".into()),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
            "test",
            "0.1",
            None,
        )
        .unwrap();
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let record = InvocationValuesRecord::new(
            RecordId::generate(RecordKind::InvocationValues),
            &instance,
            &continuation,
            &configuration,
        )
        .unwrap();
        assert!(record.matches_configuration(&configuration));
        assert!(record.entries().is_empty());
        assert_eq!(record.observed_at().clock(), ClockQuality::Unknown);
        assert_eq!(
            InvocationValuesRecord::decode(&record.to_canonical_bytes()).unwrap(),
            record
        );
        assert_eq!(record.arguments()[0].value(), values.values()[0].digest());

        let body = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let malformed_entry = body.replace("\"entries\":[]", "\"entries\":[42]");
        assert_ne!(
            malformed_entry, body,
            "fixture must alter the entries member"
        );
        assert!(InvocationValuesRecord::decode(malformed_entry.as_bytes()).is_err());
    }

    #[test]
    fn root_invocation_fact_refuses_legacy_configuration_without_typed_arguments() {
        let configuration =
            EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            ContentDigest::compute(DigestDomain::DefinitionText, b"ritual"),
            ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
            None,
            None,
            ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
            configuration.digest(),
            RecordId::generate(RecordKind::Capture),
            ContentDigest::compute(DigestDomain::Tree, b"tree"),
            crate::GraphInstanceSource::ExternalLocalPath("/outside/ritual".into()),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
            "test",
            "0.1",
            None,
        )
        .unwrap();
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();

        assert!(
            InvocationValuesRecord::new(
                RecordId::generate(RecordKind::InvocationValues),
                &instance,
                &continuation,
                &configuration,
            )
            .is_err()
        );
    }

    #[test]
    fn invocation_fact_refuses_mismatched_root_identity_and_noncanonical_order() {
        let values = InvocationValues::resolve(
            &BTreeMap::from([(
                Name::new("tier").unwrap(),
                ArgumentDeclaration::new(None, Some(CanonicalJson::string("mid"))).unwrap(),
            )]),
            &BTreeMap::new(),
        )
        .unwrap();
        let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
            &[],
            EntrySelectionSource::AutomaticSoleEntry,
            &values,
        );
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            ContentDigest::compute(DigestDomain::DefinitionText, b"ritual"),
            ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
            None,
            None,
            ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
            configuration.digest(),
            RecordId::generate(RecordKind::Capture),
            ContentDigest::compute(DigestDomain::Tree, b"tree"),
            crate::GraphInstanceSource::ExternalLocalPath("/outside/ritual".into()),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
            "test",
            "0.1",
            None,
        )
        .unwrap();
        let root = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let id = RecordId::generate(RecordKind::InvocationValues);

        assert!(
            InvocationValuesRecord::new(
                RecordId::generate(RecordKind::GraphInstance),
                &instance,
                &root,
                &configuration,
            )
            .is_err()
        );
        assert!(
            InvocationValuesRecord::new(
                id,
                &instance,
                &ExecutionContinuationRecord::child(
                    RecordId::generate(RecordKind::ExecutionContinuation),
                    instance.id(),
                    root.id(),
                    Vec::new(),
                )
                .unwrap(),
                &configuration,
            )
            .is_err()
        );

        let record = InvocationValuesRecord::new(id, &instance, &root, &configuration).unwrap();
        let canonical = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let unsorted_entries = canonical.replace("\"entries\":[]", "\"entries\":[\"z\",\"a\"]");
        assert_ne!(canonical, unsorted_entries);
        assert!(InvocationValuesRecord::decode(unsorted_entries.as_bytes()).is_err());

        let wrong_domain = canonical.replace(
            "\"effective_configuration\":\"effective-configuration:",
            "\"effective_configuration\":\"tree:",
        );
        assert_ne!(canonical, wrong_domain);
        assert!(InvocationValuesRecord::decode(wrong_domain.as_bytes()).is_err());

        let noncanonical = canonical.replacen('{', "{ ", 1);
        assert_ne!(canonical, noncanonical);
        assert!(InvocationValuesRecord::decode(noncanonical.as_bytes()).is_err());
    }
}
