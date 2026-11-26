//! The durable stop fact for one fail-fast group occurrence.
//!
//! The staged local occurrence key follows the reference model's pair of
//! visit scope path and common anchor-fact identities. Expansion-instance
//! anchors are not implemented. Recovery places a stop in its writer's lineage
//! and checks the facts it names; resume refuses a branch that carries one, and
//! reclamation continues to fail closed for this family.

use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, member, parsed, record_identity,
};
use giwri_domain::{CanonicalJson, DigestDomain, RecordId, RecordKind};
use giwri_grammar::Name;

/// The stable causal key of one group occurrence across resume.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GroupStopKey {
    scope_continuation: RecordId,
    group: Name,
    scope_path: Vec<RecordId>,
    /// Common anchor fact identities in canonical sorted order.
    anchors: Vec<RecordId>,
}

impl GroupStopKey {
    /// Builds a key, preserving visit path order and canonicalizing anchors.
    ///
    /// Expansion-specific identities are not accepted until their typed
    /// records and occurrence relation are implemented.
    ///
    /// # Errors
    ///
    /// Refuses wrong record families, repeated visit or anchor IDs, and
    /// expansion identity anchors that this slice cannot validate.
    pub fn new(
        scope_continuation: RecordId,
        group: Name,
        scope_path: Vec<RecordId>,
        mut anchors: Vec<RecordId>,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(
            scope_continuation,
            RecordKind::ExecutionContinuation,
            "scope_continuation",
        )?;
        for visit in &scope_path {
            validate_record_kind(*visit, RecordKind::LoopVisit, "scope_path")?;
        }
        if has_duplicates(&scope_path) {
            return Err(BodyReader::wrong_shape(
                "scope_path",
                "unique ordered LoopVisit identities",
            ));
        }
        validate_anchors(&anchors)?;
        if has_duplicates(&anchors) {
            return Err(BodyReader::wrong_shape(
                "anchors",
                "unique common anchor fact identities",
            ));
        }
        anchors.sort_by_key(ToString::to_string);
        let key = Self {
            scope_continuation,
            group,
            scope_path,
            anchors,
        };
        Ok(key)
    }

    /// The stable first continuation in the lineage scope.
    #[must_use]
    pub const fn scope_continuation(&self) -> RecordId {
        self.scope_continuation
    }

    /// The authored fail-fast group name.
    #[must_use]
    pub const fn group(&self) -> &Name {
        &self.group
    }

    /// The ordered enclosing loop visit path; empty at root scope.
    #[must_use]
    pub fn scope_path(&self) -> &[RecordId] {
        &self.scope_path
    }

    /// The common anchor fact IDs in canonical order.
    #[must_use]
    pub fn anchors(&self) -> &[RecordId] {
        &self.anchors
    }
}

/// One durable fail-fast stop for a group occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupStopRecord {
    id: RecordId,
    /// The continuation that wrote the stop; distinct from its stable key.
    continuation: RecordId,
    key: GroupStopKey,
}

impl GroupStopRecord {
    /// Digest domain for canonical `GroupStop` bodies.
    pub const DOMAIN: DigestDomain = DigestDomain::GroupStop;
    /// This family's closed canonical body schema.
    pub const SCHEMA: i32 = 1;

    /// Creates a stop record with a separate writer and stable causal key.
    ///
    /// # Errors
    ///
    /// Refuses an identity or writer continuation from the wrong family.
    pub fn new(
        id: RecordId,
        continuation: RecordId,
        key: GroupStopKey,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::GroupStop, "id")?;
        validate_record_kind(
            continuation,
            RecordKind::ExecutionContinuation,
            "continuation",
        )?;
        Ok(Self {
            id,
            continuation,
            key,
        })
    }

    /// The record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that wrote the stop.
    #[must_use]
    pub const fn continuation(&self) -> RecordId {
        self.continuation
    }

    /// The stable group-occurrence key, including its scope continuation.
    #[must_use]
    pub const fn key(&self) -> &GroupStopKey {
        &self.key
    }

    /// Encodes this family's closed canonical V1 body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body_with_schema(
            Self::SCHEMA,
            vec![
                member(
                    "anchors",
                    CanonicalJson::array(
                        self.key
                            .anchors
                            .iter()
                            .map(|id| CanonicalJson::string(id.to_string())),
                    ),
                ),
                member(
                    "continuation",
                    CanonicalJson::string(self.continuation.to_string()),
                ),
                member("group", CanonicalJson::string(self.key.group.as_str())),
                member("id", CanonicalJson::string(self.id.to_string())),
                member(
                    "scope_continuation",
                    CanonicalJson::string(self.key.scope_continuation.to_string()),
                ),
                member(
                    "scope_path",
                    CanonicalJson::array(
                        self.key
                            .scope_path
                            .iter()
                            .map(|id| CanonicalJson::string(id.to_string())),
                    ),
                ),
            ],
        )
    }

    /// Decodes one complete, canonical, closed `GroupStop` V1 body.
    ///
    /// # Errors
    ///
    /// Refuses malformed/noncanonical bytes, unknown fields, unsupported
    /// schemas, and locally invalid key shapes.
    // clone-accepted: GroupStop decoder preserves its own canonical key and anchor checks; sharing AdmissionDecision's similar code would couple authority contracts.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            let id = record_identity(reader, RecordKind::GroupStop)?;
            let continuation =
                typed_reference(reader, "continuation", RecordKind::ExecutionContinuation)?;
            let scope_continuation = typed_reference(
                reader,
                "scope_continuation",
                RecordKind::ExecutionContinuation,
            )?;
            let group = reader.named("group", |text| text.parse::<Name>().ok())?;
            let scope_path = decode_id_array(reader, "scope_path", RecordKind::LoopVisit)?;
            let anchors = decode_id_array_any(reader, "anchors")?;
            let key = GroupStopKey::new(scope_continuation, group, scope_path, anchors)?;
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
                    "anchors",
                    "sorted unique common anchor fact identities",
                ));
            }
            Ok(Self {
                id,
                continuation,
                key,
            })
        })?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape("group_stop", "canonical V1 bytes"));
        }
        Ok(record)
    }
}

/// The group-occurrence key as one nested object, shared by the families
/// that are keyed on a group occurrence beside `GroupStop`.
pub(crate) fn occurrence_key_value(key: &GroupStopKey) -> CanonicalJson {
    let ids = |ids: &[RecordId]| {
        CanonicalJson::array(ids.iter().map(|id| CanonicalJson::string(id.to_string())))
    };
    CanonicalJson::object_of_distinct_members(vec![
        member("anchors", ids(&key.anchors)),
        member("group", CanonicalJson::string(key.group.as_str())),
        member(
            "scope_continuation",
            CanonicalJson::string(key.scope_continuation.to_string()),
        ),
        member("scope_path", ids(&key.scope_path)),
    ])
}

/// Reads [`occurrence_key_value`] back, refusing anchors out of order.
// clone-accepted: the nested-key decoder of the families keyed on a group occurrence reads the same members as GroupStop's flat body, which keeps its own frozen layout.
pub(crate) fn decode_occurrence_key(
    reader: &BodyReader<'_>,
) -> Result<GroupStopKey, RecordDecodeError> {
    let scope_continuation = typed_reference(
        reader,
        "scope_continuation",
        RecordKind::ExecutionContinuation,
    )?;
    let group = reader.named("group", |text| text.parse::<Name>().ok())?;
    let scope_path = decode_id_array(reader, "scope_path", RecordKind::LoopVisit)?;
    let anchors = decode_id_array_any(reader, "anchors")?;
    let key = GroupStopKey::new(scope_continuation, group, scope_path, anchors.clone())?;
    if key.anchors != anchors {
        return Err(BodyReader::wrong_shape(
            "anchors",
            "sorted unique common anchor fact identities",
        ));
    }
    Ok(key)
}

fn decode_id_array(
    reader: &BodyReader<'_>,
    member_name: &str,
    expected: RecordKind,
) -> Result<Vec<RecordId>, RecordDecodeError> {
    reader
        .array(member_name)?
        .iter()
        .map(|value| {
            let text = value.text().ok_or_else(|| {
                BodyReader::wrong_shape(member_name, "an array of typed record identities")
            })?;
            let id = text
                .parse::<RecordId>()
                .map_err(|_| RecordDecodeError::UnreadableValue {
                    member: member_name.to_owned(),
                    value: text.to_owned(),
                })?;
            validate_record_kind(id, expected, member_name)?;
            Ok(id)
        })
        .collect()
}

fn decode_id_array_any(
    reader: &BodyReader<'_>,
    member_name: &str,
) -> Result<Vec<RecordId>, RecordDecodeError> {
    reader
        .array(member_name)?
        .iter()
        .map(|value| {
            let text = value.text().ok_or_else(|| {
                BodyReader::wrong_shape(member_name, "an array of typed record identities")
            })?;
            text.parse::<RecordId>()
                .map_err(|_| RecordDecodeError::UnreadableValue {
                    member: member_name.to_owned(),
                    value: text.to_owned(),
                })
        })
        .collect()
}

fn validate_anchors(anchors: &[RecordId]) -> Result<(), RecordDecodeError> {
    if anchors.iter().any(|anchor| {
        matches!(
            anchor.kind(),
            RecordKind::ExpansionInstance | RecordKind::MappedOccurrence
        )
    }) {
        return Err(BodyReader::wrong_shape(
            "anchors",
            "currently supported static common anchor fact identities",
        ));
    }
    Ok(())
}

// clone-accepted: GroupStop's own canonical-key validation remains local instead of linking this versioned record protocol to staged AdmissionDecision code.
fn has_duplicates(ids: &[RecordId]) -> bool {
    let mut rendered = ids.iter().map(ToString::to_string).collect::<Vec<_>>();
    rendered.sort();
    rendered.windows(2).any(|pair| pair[0] == pair[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{DigestDomain, RecordId, RecordKind};
    use giwri_grammar::Name;

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn key() -> GroupStopKey {
        let first = id(RecordKind::Activation);
        let second = id(RecordKind::LoopVisit);
        GroupStopKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("test_shards").unwrap(),
            vec![id(RecordKind::LoopVisit), id(RecordKind::LoopVisit)],
            vec![second, first],
        )
        .unwrap()
    }

    #[test]
    fn key_sorts_anchor_ids_and_preserves_loop_scope_order() {
        let mut scope = vec![id(RecordKind::LoopVisit), id(RecordKind::LoopVisit)];
        scope.sort_by_key(ToString::to_string);
        scope.reverse();
        let mut anchors = vec![id(RecordKind::Activation), id(RecordKind::LoopVisit)];
        anchors.sort_by_key(ToString::to_string);
        anchors.reverse();
        let key = GroupStopKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("test_shards").unwrap(),
            scope.clone(),
            anchors.clone(),
        )
        .unwrap();
        assert_eq!(key.scope_path(), scope);
        anchors.sort_by_key(ToString::to_string);
        assert_eq!(key.anchors(), anchors);
    }

    #[test]
    fn key_rejects_duplicate_scope_and_anchor_ids_without_reordering_scope() {
        let visit = id(RecordKind::LoopVisit);
        assert!(
            GroupStopKey::new(
                id(RecordKind::ExecutionContinuation),
                Name::new("test_shards").unwrap(),
                vec![visit, visit],
                vec![],
            )
            .is_err()
        );

        let anchor = id(RecordKind::Activation);
        assert!(
            GroupStopKey::new(
                id(RecordKind::ExecutionContinuation),
                Name::new("test_shards").unwrap(),
                vec![],
                vec![anchor, anchor],
            )
            .is_err()
        );
    }

    #[test]
    fn expansion_identity_anchors_are_not_yet_supported() {
        assert!(
            GroupStopKey::new(
                id(RecordKind::ExecutionContinuation),
                Name::new("test_shards").unwrap(),
                vec![],
                vec![id(RecordKind::ExpansionInstance)],
            )
            .is_err()
        );
    }

    #[test]
    fn group_stop_codec_round_trips_scope_key_separately_from_owner() {
        let key = key();
        let record = GroupStopRecord::new(
            id(RecordKind::GroupStop),
            id(RecordKind::ExecutionContinuation),
            key,
        )
        .unwrap();
        assert_eq!(GroupStopRecord::DOMAIN, DigestDomain::GroupStop);
        assert_eq!(GroupStopRecord::SCHEMA, 1);
        let decoded = GroupStopRecord::decode(&record.to_canonical_bytes()).unwrap();
        assert_eq!(decoded, record);
        assert_ne!(decoded.continuation(), decoded.key().scope_continuation());
    }

    #[test]
    fn group_stop_decoder_refuses_unsorted_anchors_and_unknown_fields() {
        let stop = GroupStopRecord::new(
            id(RecordKind::GroupStop),
            id(RecordKind::ExecutionContinuation),
            key(),
        )
        .unwrap();
        let canonical = CanonicalJson::parse(&stop.to_canonical_bytes()).unwrap();
        let mut members = canonical.members().unwrap().to_vec();
        let (_, anchors) = members
            .iter_mut()
            .find(|(name, _)| name == "anchors")
            .unwrap();
        let mut anchor_values = anchors.items().unwrap().to_vec();
        anchor_values.reverse();
        *anchors = CanonicalJson::array(anchor_values);
        let unsorted =
            CanonicalJson::object_of_distinct_members(members.clone()).to_canonical_bytes();
        assert!(GroupStopRecord::decode(&unsorted).is_err());

        let canonical = CanonicalJson::parse(&stop.to_canonical_bytes()).unwrap();
        let mut members = canonical.members().unwrap().to_vec();
        members.push(("future_field".into(), CanonicalJson::null()));
        let unknown = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(GroupStopRecord::decode(&unknown).is_err());
    }

    #[test]
    fn group_stop_decoder_refuses_unsupported_schema_and_noncanonical_bytes() {
        let stop = GroupStopRecord::new(
            id(RecordKind::GroupStop),
            id(RecordKind::ExecutionContinuation),
            key(),
        )
        .unwrap();
        let canonical = CanonicalJson::parse(&stop.to_canonical_bytes()).unwrap();
        let mut members = canonical.members().unwrap().to_vec();
        let (_, schema) = members
            .iter_mut()
            .find(|(name, _)| name == "schema")
            .unwrap();
        *schema = CanonicalJson::integer(2);
        let unsupported = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(GroupStopRecord::decode(&unsupported).is_err());

        let canonical = stop.to_canonical_bytes();
        let noncanonical = [b" ".as_slice(), canonical.as_slice()].concat();
        assert!(GroupStopRecord::decode(&noncanonical).is_err());
    }

    /// The stop body with one member replaced.
    fn with_member(stop: &GroupStopRecord, name: &str, value: CanonicalJson) -> Vec<u8> {
        let canonical = CanonicalJson::parse(&stop.to_canonical_bytes()).unwrap();
        let mut members = canonical.members().unwrap().to_vec();
        members
            .iter_mut()
            .find(|(member, _)| member == name)
            .unwrap()
            .1 = value;
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    #[test]
    fn identities_of_the_wrong_family_are_refused() {
        let wrong = id(RecordKind::Activation);
        let group = Name::new("test_shards").unwrap();
        assert!(GroupStopKey::new(wrong, group.clone(), vec![], vec![]).is_err());
        assert!(
            GroupStopKey::new(
                id(RecordKind::ExecutionContinuation),
                group,
                vec![wrong],
                vec![]
            )
            .is_err()
        );
        assert!(GroupStopRecord::new(wrong, id(RecordKind::ExecutionContinuation), key()).is_err());
        assert!(GroupStopRecord::new(id(RecordKind::GroupStop), wrong, key()).is_err());
    }

    #[test]
    fn a_stop_naming_an_unreadable_identity_is_refused_at_its_member() {
        let stop = GroupStopRecord::new(
            id(RecordKind::GroupStop),
            id(RecordKind::ExecutionContinuation),
            key(),
        )
        .unwrap();
        let text = |value: &str| CanonicalJson::string(value);
        for (member, value) in [
            (
                "scope_continuation",
                text(&id(RecordKind::Activation).to_string()),
            ),
            (
                "scope_path",
                CanonicalJson::array([CanonicalJson::integer(1)]),
            ),
            ("scope_path", CanonicalJson::array([text("not-an-id")])),
            (
                "scope_path",
                CanonicalJson::array([text(&id(RecordKind::Activation).to_string())]),
            ),
            ("anchors", CanonicalJson::array([CanonicalJson::integer(1)])),
            ("anchors", CanonicalJson::array([text("not-an-id")])),
        ] {
            let error =
                GroupStopRecord::decode(&with_member(&stop, member, value.clone())).unwrap_err();
            assert!(
                error.to_string().contains(member),
                "{member} {value:?}: {error}"
            );
        }
    }

    #[test]
    fn a_nested_occurrence_key_round_trips_and_refuses_unsorted_or_mistyped_members() {
        let key = key();
        let value = occurrence_key_value(&key);
        assert_eq!(
            BodyReader::item("key", &value, decode_occurrence_key),
            Ok(key.clone())
        );
        let mut members = value.members().unwrap().to_vec();
        let reversed: Vec<_> = key
            .anchors()
            .iter()
            .rev()
            .map(|anchor| CanonicalJson::string(anchor.to_string()))
            .collect();
        members
            .iter_mut()
            .find(|(name, _)| name == "anchors")
            .unwrap()
            .1 = CanonicalJson::array(reversed);
        let unsorted = CanonicalJson::object_of_distinct_members(members.clone());
        assert!(BodyReader::item("key", &unsorted, decode_occurrence_key).is_err());
        members
            .iter_mut()
            .find(|(name, _)| name == "scope_continuation")
            .unwrap()
            .1 = CanonicalJson::string(id(RecordKind::Activation).to_string());
        let mistyped = CanonicalJson::object_of_distinct_members(members);
        assert!(BodyReader::item("key", &mistyped, decode_occurrence_key).is_err());
    }
}
