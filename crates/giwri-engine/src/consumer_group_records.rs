//! The durable facts of a concurrency group occurrence beside its
//! `GroupStop`: the order-free cohort result, and the claims that fix each
//! fail-fast member's one final record.
//!
//! Both families are keyed on the group occurrence ([`GroupStopKey`]: the
//! lineage's scope continuation, the group, the visit path, and the members'
//! common anchors) and record the continuation that wrote them separately,
//! so recovery places them in one lineage (plan §4.8, §5.5, Y1).

use crate::GroupStopKey;
use crate::group_stop_record::{decode_occurrence_key, occurrence_key_value};
use crate::record_encoding::typed_references::{typed_reference, validate_record_kind};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body_with_schema, member, parsed, record_identity,
};
use giwri_domain::{CanonicalJson, DigestDomain, RecordId, RecordKind};
use giwri_grammar::Name;

/// One group occurrence's cohort result: the selected outcome, or none when
/// the members' results matched no declared outcome (`contract_failed`,
/// `group_outcome_unmatched`). The members counted are provenance and causal
/// predecessors; nothing in the result depends on their completion order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupResultRecord {
    id: RecordId,
    owner: RecordId,
    key: GroupStopKey,
    members: Vec<RecordId>,
    outcome: Option<Name>,
    stop: Option<RecordId>,
}

impl GroupResultRecord {
    /// This family's body schema.
    pub const SCHEMA: i32 = 1;
    /// Content identity domain of the family.
    pub const DOMAIN: DigestDomain = DigestDomain::GroupResult;

    /// A cohort result over `members` (in declared order).
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families or a repeated member.
    pub fn new(
        id: RecordId,
        owner: RecordId,
        key: GroupStopKey,
        members: Vec<RecordId>,
        outcome: Option<Name>,
        stop: Option<RecordId>,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::GroupResult, "id")?;
        validate_record_kind(owner, RecordKind::ExecutionContinuation, "owner")?;
        for (index, member) in members.iter().enumerate() {
            validate_record_kind(*member, RecordKind::Activation, "members")?;
            if members[..index].contains(member) {
                return Err(BodyReader::wrong_shape(
                    "members",
                    "distinct member Activations",
                ));
            }
        }
        if let Some(stop) = stop {
            validate_record_kind(stop, RecordKind::GroupStop, "stop")?;
        }
        Ok(Self {
            id,
            owner,
            key,
            members,
            outcome,
            stop,
        })
    }

    /// The record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that wrote the result.
    #[must_use]
    pub const fn owner(&self) -> RecordId {
        self.owner
    }

    /// The group occurrence.
    #[must_use]
    pub const fn key(&self) -> &GroupStopKey {
        &self.key
    }

    /// The member Activations counted, in declared order; `n` is their count.
    #[must_use]
    pub fn members(&self) -> &[RecordId] {
        &self.members
    }

    /// The selected declared outcome; `None` is an unmatched result.
    #[must_use]
    pub const fn outcome(&self) -> Option<&Name> {
        self.outcome.as_ref()
    }

    /// The occurrence's `GroupStop`, when the fail-fast stop fired.
    #[must_use]
    pub const fn stop(&self) -> Option<RecordId> {
        self.stop
    }

    /// The canonical body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut members = vec![
            member("id", CanonicalJson::string(self.id.to_string())),
            member("key", occurrence_key_value(&self.key)),
            member(
                "members",
                CanonicalJson::array(
                    self.members
                        .iter()
                        .map(|member| CanonicalJson::string(member.to_string())),
                ),
            ),
            member("owner", CanonicalJson::string(self.owner.to_string())),
        ];
        if let Some(outcome) = &self.outcome {
            members.push(member("outcome", CanonicalJson::string(outcome.as_str())));
        }
        if let Some(stop) = self.stop {
            members.push(member("stop", CanonicalJson::string(stop.to_string())));
        }
        body_with_schema(Self::SCHEMA, members)
    }

    /// Decode one canonical body.
    ///
    /// # Errors
    ///
    /// Refuses another schema, unknown members, wrong families, and
    /// non-canonical bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&body, Self::SCHEMA, |reader| {
            let members = reader
                .array("members")?
                .iter()
                .map(|value| {
                    value
                        .text()
                        .and_then(|text| text.parse::<RecordId>().ok())
                        .ok_or_else(|| BodyReader::wrong_shape("members", "record identities"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let outcome = reader
                .optional_text("outcome")?
                .map(|text| {
                    Name::new(text).map_err(|_| RecordDecodeError::UnreadableValue {
                        member: "outcome".to_owned(),
                        value: text.to_owned(),
                    })
                })
                .transpose()?;
            let stop = reader
                .optional_member("stop")
                .map(|_| typed_reference(reader, "stop", RecordKind::GroupStop))
                .transpose()?;
            Self::new(
                record_identity(reader, RecordKind::GroupResult)?,
                typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                reader.object("key", decode_occurrence_key)?,
                members,
                outcome,
                stop,
            )
        })?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "body",
                "canonical GroupResult bytes",
            ));
        }
        Ok(record)
    }
}

/// Which claim a [`MemberClaimRecord`] makes on one fail-fast member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemberClaim {
    /// Recorded at dispatch: reserves the member's final record for its
    /// runner (plan §4.8, R6).
    Launch,
    /// The member never launched; this claim is its final record.
    Cancel,
    /// After a `GroupStop`, the launched member's final record is
    /// `cancelled`, whatever its process did.
    Stop,
    /// The runner staged its candidate outputs durably and fixes the member's
    /// own result as its final record.
    Settlement,
}

impl MemberClaim {
    /// The recorded spelling.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Cancel => "cancel",
            Self::Stop => "stop",
            Self::Settlement => "settlement",
        }
    }

    fn of_keyword(text: &str) -> Option<Self> {
        match text {
            "launch" => Some(Self::Launch),
            "cancel" => Some(Self::Cancel),
            "stop" => Some(Self::Stop),
            "settlement" => Some(Self::Settlement),
            _ => None,
        }
    }

    /// Whether the claim competes on the final-record key (launch or
    /// cancel), as opposed to the launched member's arbitration key (stop or
    /// settlement).
    #[must_use]
    pub const fn on_final_record_key(self) -> bool {
        matches!(self, Self::Launch | Self::Cancel)
    }
}

/// One claim on one member of one group occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberClaimRecord {
    id: RecordId,
    owner: RecordId,
    key: GroupStopKey,
    member: RecordId,
    claim: MemberClaim,
}

impl MemberClaimRecord {
    /// This family's body schema.
    pub const SCHEMA: i32 = 1;
    /// Content identity domain of the family.
    pub const DOMAIN: DigestDomain = DigestDomain::MemberClaim;

    /// A claim by `owner` on `member` of the occurrence `key`.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families.
    pub fn new(
        id: RecordId,
        owner: RecordId,
        key: GroupStopKey,
        member: RecordId,
        claim: MemberClaim,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(id, RecordKind::MemberClaim, "id")?;
        validate_record_kind(owner, RecordKind::ExecutionContinuation, "owner")?;
        validate_record_kind(member, RecordKind::Activation, "member")?;
        Ok(Self {
            id,
            owner,
            key,
            member,
            claim,
        })
    }

    /// The record identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The continuation that wrote the claim.
    #[must_use]
    pub const fn owner(&self) -> RecordId {
        self.owner
    }

    /// The group occurrence.
    #[must_use]
    pub const fn key(&self) -> &GroupStopKey {
        &self.key
    }

    /// The claimed member Activation.
    #[must_use]
    pub const fn member(&self) -> RecordId {
        self.member
    }

    /// Which claim it is.
    #[must_use]
    pub const fn claim(&self) -> MemberClaim {
        self.claim
    }

    /// The canonical body.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body_with_schema(
            Self::SCHEMA,
            vec![
                member("claim", CanonicalJson::string(self.claim.keyword())),
                member("id", CanonicalJson::string(self.id.to_string())),
                member("key", occurrence_key_value(&self.key)),
                member("member", CanonicalJson::string(self.member.to_string())),
                member("owner", CanonicalJson::string(self.owner.to_string())),
            ],
        )
    }

    /// Decode one canonical body.
    ///
    /// # Errors
    ///
    /// Refuses another schema, unknown members, wrong families, and
    /// non-canonical bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        let record = BodyReader::of_record_schema(&body, Self::SCHEMA, |reader| {
            Self::new(
                record_identity(reader, RecordKind::MemberClaim)?,
                typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                reader.object("key", decode_occurrence_key)?,
                typed_reference(reader, "member", RecordKind::Activation)?,
                reader.named("claim", MemberClaim::of_keyword)?,
            )
        })?;
        if record.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "body",
                "canonical MemberClaim bytes",
            ));
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn key() -> GroupStopKey {
        GroupStopKey::new(
            id(RecordKind::ExecutionContinuation),
            Name::new("suites").unwrap(),
            vec![id(RecordKind::LoopVisit)],
            vec![id(RecordKind::Activation), id(RecordKind::Activation)],
        )
        .unwrap()
    }

    #[test]
    fn a_group_result_round_trips_matched_unmatched_and_stopped() {
        let members = vec![id(RecordKind::Activation), id(RecordKind::Activation)];
        for (outcome, stop) in [
            (Some(Name::new("ok").unwrap()), None),
            (None, None),
            (
                Some(Name::new("stopped").unwrap()),
                Some(id(RecordKind::GroupStop)),
            ),
        ] {
            let record = GroupResultRecord::new(
                id(RecordKind::GroupResult),
                id(RecordKind::ExecutionContinuation),
                key(),
                members.clone(),
                outcome.clone(),
                stop,
            )
            .unwrap();
            let decoded = GroupResultRecord::decode(&record.to_canonical_bytes()).unwrap();
            assert_eq!(decoded, record);
            assert_eq!(decoded.outcome(), outcome.as_ref());
            assert_eq!(decoded.stop(), stop);
            assert_eq!(decoded.members(), members.as_slice());
            assert_eq!(decoded.key().group().as_str(), "suites");
            assert_eq!(decoded.owner().kind(), RecordKind::ExecutionContinuation);
        }
        assert_eq!(GroupResultRecord::DOMAIN, DigestDomain::GroupResult);
    }

    #[test]
    fn malformed_group_results_are_refused() {
        let member = id(RecordKind::Activation);
        let owner = id(RecordKind::ExecutionContinuation);
        let result = id(RecordKind::GroupResult);
        assert!(
            GroupResultRecord::new(id(RecordKind::Activation), owner, key(), vec![], None, None)
                .is_err()
        );
        assert!(GroupResultRecord::new(result, member, key(), vec![], None, None).is_err());
        assert!(GroupResultRecord::new(result, owner, key(), vec![owner], None, None).is_err());
        assert!(
            GroupResultRecord::new(result, owner, key(), vec![member, member], None, None).is_err()
        );
        assert!(
            GroupResultRecord::new(result, owner, key(), vec![member], None, Some(member)).is_err()
        );
        let record = GroupResultRecord::new(
            result,
            owner,
            key(),
            vec![member],
            Some(Name::new("ok").unwrap()),
            Some(id(RecordKind::GroupStop)),
        )
        .unwrap();
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        for (from, to) in [
            ("\"outcome\":\"ok\"", "\"outcome\":\"not a name\""),
            (&format!("[\"{member}\"]") as &str, "[1]"),
            ("\"schema\":1", "\"schema\":2"),
        ] {
            let changed = text.replace(from, to);
            assert_ne!(changed, text);
            assert!(
                GroupResultRecord::decode(changed.as_bytes()).is_err(),
                "{from}"
            );
        }
        let anchors = record.key().anchors();
        let swapped = text.replace(
            &format!("[\"{}\",\"{}\"]", anchors[0], anchors[1]),
            &format!("[\"{}\",\"{}\"]", anchors[1], anchors[0]),
        );
        assert_ne!(swapped, text);
        assert!(GroupResultRecord::decode(swapped.as_bytes()).is_err());
        assert!(GroupResultRecord::decode(text.replacen(':', ": ", 1).as_bytes()).is_err());
    }

    #[test]
    fn every_member_claim_round_trips_and_names_its_key() {
        for claim in [
            MemberClaim::Launch,
            MemberClaim::Cancel,
            MemberClaim::Stop,
            MemberClaim::Settlement,
        ] {
            let record = MemberClaimRecord::new(
                id(RecordKind::MemberClaim),
                id(RecordKind::ExecutionContinuation),
                key(),
                id(RecordKind::Activation),
                claim,
            )
            .unwrap();
            let decoded = MemberClaimRecord::decode(&record.to_canonical_bytes()).unwrap();
            assert_eq!(decoded, record);
            assert_eq!(decoded.claim(), claim);
            assert_eq!(decoded.member().kind(), RecordKind::Activation);
            assert_eq!(decoded.owner().kind(), RecordKind::ExecutionContinuation);
            assert_eq!(decoded.key().group().as_str(), "suites");
            assert_eq!(
                claim.on_final_record_key(),
                matches!(claim, MemberClaim::Launch | MemberClaim::Cancel)
            );
            assert_eq!(MemberClaim::of_keyword(claim.keyword()), Some(claim));
        }
        assert_eq!(MemberClaim::of_keyword("other"), None);
        assert_eq!(MemberClaimRecord::DOMAIN, DigestDomain::MemberClaim);
    }

    #[test]
    fn malformed_member_claims_are_refused() {
        let owner = id(RecordKind::ExecutionContinuation);
        let member = id(RecordKind::Activation);
        let claim = id(RecordKind::MemberClaim);
        assert!(MemberClaimRecord::new(member, owner, key(), member, MemberClaim::Stop).is_err());
        assert!(MemberClaimRecord::new(claim, member, key(), member, MemberClaim::Stop).is_err());
        assert!(MemberClaimRecord::new(claim, owner, key(), owner, MemberClaim::Stop).is_err());
        let record =
            MemberClaimRecord::new(claim, owner, key(), member, MemberClaim::Stop).unwrap();
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        assert!(
            MemberClaimRecord::decode(text.replace("\"stop\"", "\"later\"").as_bytes()).is_err()
        );
        assert!(MemberClaimRecord::decode(text.replacen(':', ": ", 1).as_bytes()).is_err());
    }
}
