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
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain, RecordId, RecordKind, WakingId};
use giwri_grammar::Name;

/// One group occurrence's cohort result: every declared outcome that holds,
/// sorted and distinct, and empty when none does (the group still resolves).
/// The members counted are provenance and causal predecessors; nothing in the
/// result depends on their completion order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupResultRecord {
    id: RecordId,
    owner: RecordId,
    key: GroupStopKey,
    members: Vec<RecordId>,
    outcomes: Vec<Name>,
    stop: Option<RecordId>,
}

impl GroupResultRecord {
    /// This family's body schema: 2 since the outcome became a set.
    pub const SCHEMA: i32 = 2;
    /// Content identity domain of the family.
    pub const DOMAIN: DigestDomain = DigestDomain::GroupResult;

    /// A cohort result over `members` (in declared order).
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families, a repeated member, and
    /// outcomes that are not sorted and distinct.
    pub fn new(
        id: RecordId,
        owner: RecordId,
        key: GroupStopKey,
        members: Vec<RecordId>,
        outcomes: Vec<Name>,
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
        if outcomes.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err(BodyReader::wrong_shape(
                "outcomes",
                "sorted distinct outcome names",
            ));
        }
        if let Some(stop) = stop {
            validate_record_kind(stop, RecordKind::GroupStop, "stop")?;
        }
        Ok(Self {
            id,
            owner,
            key,
            members,
            outcomes,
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

    /// Every declared outcome that holds, sorted; empty when none does.
    #[must_use]
    pub fn outcomes(&self) -> &[Name] {
        &self.outcomes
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
            member(
                "outcomes",
                CanonicalJson::array(
                    self.outcomes
                        .iter()
                        .map(|outcome| CanonicalJson::string(outcome.as_str())),
                ),
            ),
            member("owner", CanonicalJson::string(self.owner.to_string())),
        ];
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
            let outcomes = reader
                .array("outcomes")?
                .iter()
                .map(|value| {
                    value
                        .text()
                        .and_then(|text| Name::new(text).ok())
                        .ok_or_else(|| BodyReader::wrong_shape("outcomes", "outcome names"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let stop = reader
                .optional_member("stop")
                .map(|_| typed_reference(reader, "stop", RecordKind::GroupStop))
                .transpose()?;
            Self::new(
                record_identity(reader, RecordKind::GroupResult)?,
                typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                reader.object("key", decode_occurrence_key)?,
                members,
                outcomes,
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

/// What a launched member's settlement claim fixes before anything it made
/// reaches the CAS: the Waking it settles, the stable identities and bodies
/// of its final record group (the `WakingResult` and the Activation's fate),
/// and every object staged privately for it (plan §4.8, revision 8.7).
///
/// Staged objects are *candidates*: none is in the CAS when the claim is
/// admitted. Publication preserves exactly these objects and then admits
/// exactly these two records, so recovery can finish it from the staging
/// without deciding anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettlementBinding {
    waking: WakingId,
    result: (RecordId, ContentDigest),
    fate: (RecordId, ContentDigest),
    staged: Vec<ContentDigest>,
}

impl SettlementBinding {
    /// The binding of one staged final record group.
    ///
    /// # Errors
    ///
    /// Refuses a result that is not a `WakingResult` body, a fate that is
    /// neither an `ActivationResolution` nor a `TerminalDisposition` body of
    /// its own family, or a staged set that does not hold both bodies.
    pub fn new(
        waking: WakingId,
        result: (RecordId, ContentDigest),
        fate: (RecordId, ContentDigest),
        staged: impl IntoIterator<Item = ContentDigest>,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(result.0, RecordKind::WakingResult, "result")?;
        let fate_domain = match fate.0.kind() {
            RecordKind::ActivationResolution => DigestDomain::ActivationResolution,
            RecordKind::TerminalDisposition => DigestDomain::TerminalDisposition,
            _ => return Err(BodyReader::wrong_shape("fate", "an Activation fate record")),
        };
        if result.1.domain() != DigestDomain::WakingResult {
            return Err(BodyReader::wrong_shape(
                "result_body",
                "a WakingResult body",
            ));
        }
        if fate.1.domain() != fate_domain {
            return Err(BodyReader::wrong_shape("fate_body", "the fate's own body"));
        }
        let mut staged: Vec<ContentDigest> = staged.into_iter().collect();
        staged.sort_by_key(ToString::to_string);
        staged.dedup();
        if !staged.contains(&result.1) || !staged.contains(&fate.1) {
            return Err(BodyReader::wrong_shape(
                "staged",
                "every staged object, both final bodies among them",
            ));
        }
        Ok(Self {
            waking,
            result,
            fate,
            staged,
        })
    }

    /// The Waking this settlement settles.
    #[must_use]
    pub const fn waking(&self) -> WakingId {
        self.waking
    }

    /// The `WakingResult` identity and body.
    #[must_use]
    pub const fn result(&self) -> (RecordId, ContentDigest) {
        self.result
    }

    /// The Activation fate's identity and body.
    #[must_use]
    pub const fn fate(&self) -> (RecordId, ContentDigest) {
        self.fate
    }

    /// Every staged object, in canonical order.
    #[must_use]
    pub fn staged(&self) -> &[ContentDigest] {
        &self.staged
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("fate", CanonicalJson::string(self.fate.0.to_string())),
            member("fate_body", CanonicalJson::string(self.fate.1.to_string())),
            member("result", CanonicalJson::string(self.result.0.to_string())),
            member(
                "result_body",
                CanonicalJson::string(self.result.1.to_string()),
            ),
            member(
                "staged",
                CanonicalJson::array(
                    self.staged
                        .iter()
                        .map(|digest| CanonicalJson::string(digest.to_string())),
                ),
            ),
            member("waking", CanonicalJson::string(self.waking.to_string())),
        ])
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let identity = |member: &str| reader.named(member, |text| text.parse::<RecordId>().ok());
        let digest = |member: &str| reader.named(member, |text| text.parse::<ContentDigest>().ok());
        let staged = reader
            .array("staged")?
            .iter()
            .map(|value| {
                value
                    .text()
                    .and_then(|text| text.parse::<ContentDigest>().ok())
                    .ok_or_else(|| BodyReader::wrong_shape("staged", "content identities"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let binding = Self::new(
            reader.named("waking", |text| text.parse::<WakingId>().ok())?,
            (identity("result")?, digest("result_body")?),
            (identity("fate")?, digest("fate_body")?),
            staged.iter().copied(),
        )?;
        if binding.staged != staged {
            return Err(BodyReader::wrong_shape(
                "staged",
                "distinct content identities in canonical order",
            ));
        }
        Ok(binding)
    }
}

/// What a schema-2 claim binds beside its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ClaimBinding {
    /// A stop claim names the `cancelled` fate its member closes with.
    Final(RecordId),
    /// A settlement claim binds its staged final record group.
    Settlement(SettlementBinding),
}

/// One claim on one member of one group occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberClaimRecord {
    id: RecordId,
    owner: RecordId,
    key: GroupStopKey,
    member: RecordId,
    claim: MemberClaim,
    binding: Option<ClaimBinding>,
}

impl MemberClaimRecord {
    /// This family's body schema for an unbound claim (launch and cancel).
    pub const SCHEMA: i32 = 1;
    /// The schema of a bound claim: a stop naming its `cancelled` fate, or a
    /// settlement binding its staged final record group. Additive: schema-1
    /// bodies keep their bytes and meaning.
    pub const BOUND_SCHEMA: i32 = 2;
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
            binding: None,
        })
    }

    /// A stop claim on a launched `member`, naming `cancelled`, the stable
    /// `TerminalDisposition` identity its runner — or fenced recovery — closes
    /// it with.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families.
    pub fn stop(
        id: RecordId,
        owner: RecordId,
        key: GroupStopKey,
        member: RecordId,
        cancelled: RecordId,
    ) -> Result<Self, RecordDecodeError> {
        validate_record_kind(cancelled, RecordKind::TerminalDisposition, "final")?;
        let mut record = Self::new(id, owner, key, member, MemberClaim::Stop)?;
        record.binding = Some(ClaimBinding::Final(cancelled));
        Ok(record)
    }

    /// A settlement claim on a launched `member`, binding its staged final
    /// record group.
    ///
    /// # Errors
    ///
    /// Refuses references of the wrong families.
    pub fn settlement(
        id: RecordId,
        owner: RecordId,
        key: GroupStopKey,
        member: RecordId,
        binding: SettlementBinding,
    ) -> Result<Self, RecordDecodeError> {
        let mut record = Self::new(id, owner, key, member, MemberClaim::Settlement)?;
        record.binding = Some(ClaimBinding::Settlement(binding));
        Ok(record)
    }

    /// The `cancelled` fate a bound stop claim names.
    #[must_use]
    pub const fn cancelled_fate(&self) -> Option<RecordId> {
        match &self.binding {
            Some(ClaimBinding::Final(fate)) => Some(*fate),
            _ => None,
        }
    }

    /// The staged final record group a bound settlement claim fixes.
    #[must_use]
    pub const fn settlement_binding(&self) -> Option<&SettlementBinding> {
        match &self.binding {
            Some(ClaimBinding::Settlement(binding)) => Some(binding),
            _ => None,
        }
    }

    /// Whether `other` makes the same claim, ignoring which record and which
    /// writer made it.
    #[must_use]
    pub fn same_semantic_body_as(&self, other: &Self) -> bool {
        self.key == other.key
            && self.member == other.member
            && self.claim == other.claim
            && self.binding == other.binding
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
        let mut members = vec![
            member("claim", CanonicalJson::string(self.claim.keyword())),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("key", occurrence_key_value(&self.key)),
            member("member", CanonicalJson::string(self.member.to_string())),
            member("owner", CanonicalJson::string(self.owner.to_string())),
        ];
        let schema = match &self.binding {
            None => Self::SCHEMA,
            Some(ClaimBinding::Final(fate)) => {
                members.push(member("final", CanonicalJson::string(fate.to_string())));
                Self::BOUND_SCHEMA
            }
            Some(ClaimBinding::Settlement(binding)) => {
                members.push(member("settlement", binding.to_canonical_value()));
                Self::BOUND_SCHEMA
            }
        };
        body_with_schema(schema, members)
    }

    /// Decode one canonical body.
    ///
    /// # Errors
    ///
    /// Refuses another schema, unknown members, wrong families, and
    /// non-canonical bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let body = parsed(bytes)?;
        let unbound = |reader: &mut BodyReader<'_>| {
            Self::new(
                record_identity(reader, RecordKind::MemberClaim)?,
                typed_reference(reader, "owner", RecordKind::ExecutionContinuation)?,
                reader.object("key", decode_occurrence_key)?,
                typed_reference(reader, "member", RecordKind::Activation)?,
                reader.named("claim", MemberClaim::of_keyword)?,
            )
        };
        let record = match BodyReader::of_record_schema(&body, Self::BOUND_SCHEMA, |reader| {
            let mut record = unbound(reader)?;
            record.binding = Some(match record.claim {
                MemberClaim::Stop => ClaimBinding::Final(typed_reference(
                    reader,
                    "final",
                    RecordKind::TerminalDisposition,
                )?),
                MemberClaim::Settlement => ClaimBinding::Settlement(
                    reader.object("settlement", SettlementBinding::decode)?,
                ),
                MemberClaim::Launch | MemberClaim::Cancel => {
                    return Err(BodyReader::wrong_shape(
                        "claim",
                        "a stop or settlement claim under the bound schema",
                    ));
                }
            });
            Ok(record)
        }) {
            Err(RecordDecodeError::UnsupportedSchema(schema))
                if schema == i64::from(Self::SCHEMA) =>
            {
                BodyReader::of_record_schema(&body, Self::SCHEMA, unbound)?
            }
            decoded => decoded?,
        };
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

    fn names(labels: &[&str]) -> Vec<Name> {
        labels
            .iter()
            .map(|label| Name::new(*label).unwrap())
            .collect()
    }

    #[test]
    fn a_group_result_round_trips_several_none_and_stopped_outcomes() {
        let members = vec![id(RecordKind::Activation), id(RecordKind::Activation)];
        for (outcomes, stop) in [
            (names(&["accept", "broken"]), None),
            (names(&["ok"]), None),
            (Vec::new(), None),
            (names(&["stopped"]), Some(id(RecordKind::GroupStop))),
        ] {
            let record = GroupResultRecord::new(
                id(RecordKind::GroupResult),
                id(RecordKind::ExecutionContinuation),
                key(),
                members.clone(),
                outcomes.clone(),
                stop,
            )
            .unwrap();
            let bytes = record.to_canonical_bytes();
            assert!(String::from_utf8_lossy(&bytes).contains("\"schema\":2"));
            let decoded = GroupResultRecord::decode(&bytes).unwrap();
            assert_eq!(decoded, record);
            assert_eq!(decoded.outcomes(), outcomes.as_slice());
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
        let none = Vec::new;
        assert!(
            GroupResultRecord::new(
                id(RecordKind::Activation),
                owner,
                key(),
                vec![],
                none(),
                None
            )
            .is_err()
        );
        assert!(GroupResultRecord::new(result, member, key(), vec![], none(), None).is_err());
        assert!(GroupResultRecord::new(result, owner, key(), vec![owner], none(), None).is_err());
        assert!(
            GroupResultRecord::new(result, owner, key(), vec![member, member], none(), None)
                .is_err()
        );
        assert!(
            GroupResultRecord::new(result, owner, key(), vec![member], none(), Some(member))
                .is_err()
        );
        for unsorted in [names(&["ok", "broken"]), names(&["ok", "ok"])] {
            assert!(
                GroupResultRecord::new(result, owner, key(), vec![member], unsorted, None).is_err()
            );
        }
        let stop = id(RecordKind::GroupStop);
        let record = GroupResultRecord::new(
            result,
            owner,
            key(),
            vec![member],
            names(&["broken", "ok"]),
            Some(stop),
        )
        .unwrap();
        let text = String::from_utf8(record.to_canonical_bytes()).unwrap();
        let wrong_stop = text.replace(
            &format!("\"stop\":\"{stop}\""),
            &format!("\"stop\":\"{member}\""),
        );
        assert_ne!(wrong_stop, text);
        assert!(
            GroupResultRecord::decode(wrong_stop.as_bytes()).is_err(),
            "the optional stop reference is typed"
        );
        for (from, to) in [
            ("[\"broken\",\"ok\"]", "[\"not a name\"]"),
            ("[\"broken\",\"ok\"]", "[\"ok\",\"broken\"]"),
            ("[\"broken\",\"ok\"]", "[\"ok\",\"ok\"]"),
            ("[\"broken\",\"ok\"]", "[1]"),
            ("\"outcomes\":[\"broken\",\"ok\"],", ""),
            (&format!("[\"{member}\"]") as &str, "[1]"),
            ("\"schema\":2", "\"schema\":1"),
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

    fn digest(domain: DigestDomain, bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(domain, bytes)
    }

    fn binding() -> SettlementBinding {
        let result = (
            id(RecordKind::WakingResult),
            digest(DigestDomain::WakingResult, b"r"),
        );
        let fate = (
            id(RecordKind::ActivationResolution),
            digest(DigestDomain::ActivationResolution, b"f"),
        );
        let slot = digest(DigestDomain::FileContent, b"slot");
        SettlementBinding::new(
            WakingId::generate(),
            result,
            fate,
            [slot, fate.1, result.1, slot],
        )
        .unwrap()
    }

    #[test]
    fn bound_stop_and_settlement_claims_round_trip_under_schema_two() {
        let owner = id(RecordKind::ExecutionContinuation);
        let member = id(RecordKind::Activation);
        let cancelled = id(RecordKind::TerminalDisposition);
        let stop =
            MemberClaimRecord::stop(id(RecordKind::MemberClaim), owner, key(), member, cancelled)
                .unwrap();
        let bytes = stop.to_canonical_bytes();
        assert!(
            String::from_utf8(bytes.clone())
                .unwrap()
                .contains("\"schema\":2")
        );
        let decoded = MemberClaimRecord::decode(&bytes).unwrap();
        assert_eq!(decoded, stop);
        assert_eq!(decoded.cancelled_fate(), Some(cancelled));
        assert_eq!(decoded.settlement_binding(), None);

        let bound = binding();
        assert_eq!(bound.staged().len(), 3, "deduplicated");
        let settlement = MemberClaimRecord::settlement(
            id(RecordKind::MemberClaim),
            owner,
            key(),
            member,
            bound.clone(),
        )
        .unwrap();
        let decoded = MemberClaimRecord::decode(&settlement.to_canonical_bytes()).unwrap();
        assert_eq!(decoded, settlement);
        assert_eq!(decoded.settlement_binding(), Some(&bound));
        assert_eq!(decoded.cancelled_fate(), None);
        assert_eq!(bound.result().0.kind(), RecordKind::WakingResult);
        assert_eq!(bound.fate().0.kind(), RecordKind::ActivationResolution);
        assert_eq!(bound.waking(), binding_waking(&bound));

        let unbound = MemberClaimRecord::new(
            id(RecordKind::MemberClaim),
            owner,
            key(),
            member,
            MemberClaim::Launch,
        )
        .unwrap();
        assert_eq!(unbound.cancelled_fate(), None);
        assert!(
            String::from_utf8(unbound.to_canonical_bytes())
                .unwrap()
                .contains("\"schema\":1")
        );

        let rewritten = MemberClaimRecord::settlement(
            id(RecordKind::MemberClaim),
            id(RecordKind::ExecutionContinuation),
            settlement.key().clone(),
            member,
            bound,
        )
        .unwrap();
        assert!(rewritten.same_semantic_body_as(&settlement));
        assert!(!rewritten.same_semantic_body_as(&stop));
    }

    fn binding_waking(binding: &SettlementBinding) -> WakingId {
        binding.waking()
    }

    #[test]
    fn malformed_bindings_are_refused() {
        let waking = WakingId::generate();
        let result = (
            id(RecordKind::WakingResult),
            digest(DigestDomain::WakingResult, b"r"),
        );
        let terminal = (
            id(RecordKind::TerminalDisposition),
            digest(DigestDomain::TerminalDisposition, b"t"),
        );
        assert!(SettlementBinding::new(waking, result, terminal, [result.1, terminal.1]).is_ok());
        assert!(SettlementBinding::new(waking, terminal, terminal, [terminal.1]).is_err());
        assert!(SettlementBinding::new(waking, result, result, [result.1]).is_err());
        let mismatched = (terminal.0, digest(DigestDomain::ActivationResolution, b"t"));
        assert!(
            SettlementBinding::new(waking, result, mismatched, [result.1, mismatched.1]).is_err()
        );
        let foreign = (result.0, digest(DigestDomain::FileContent, b"r"));
        assert!(
            SettlementBinding::new(waking, foreign, terminal, [foreign.1, terminal.1]).is_err()
        );
        assert!(SettlementBinding::new(waking, result, terminal, [result.1]).is_err());
        assert!(
            MemberClaimRecord::stop(
                id(RecordKind::MemberClaim),
                id(RecordKind::ExecutionContinuation),
                key(),
                id(RecordKind::Activation),
                id(RecordKind::ActivationResolution),
            )
            .is_err()
        );

        let owner = id(RecordKind::ExecutionContinuation);
        let member = id(RecordKind::Activation);
        let settlement = MemberClaimRecord::settlement(
            id(RecordKind::MemberClaim),
            owner,
            key(),
            member,
            binding(),
        )
        .unwrap();
        let text = String::from_utf8(settlement.to_canonical_bytes()).unwrap();
        let staged = settlement.settlement_binding().unwrap().staged();
        let reordered = text.replacen(
            &format!("\"{}\",\"{}\"", staged[0], staged[1]),
            &format!("\"{}\",\"{}\"", staged[1], staged[0]),
            1,
        );
        assert_ne!(reordered, text);
        assert!(MemberClaimRecord::decode(reordered.as_bytes()).is_err());
        for (from, to) in [
            ("\"settlement\",\"id\"", "\"launch\",\"id\""),
            ("\"staged\":[", "\"staged\":[1,"),
            ("\"schema\":2", "\"schema\":3"),
        ] {
            let changed = text.replace(from, to);
            assert_ne!(changed, text, "{from}");
            assert!(
                MemberClaimRecord::decode(changed.as_bytes()).is_err(),
                "{from}"
            );
        }
        let unbound_settlement = text.replace("\"schema\":2", "\"schema\":1");
        assert!(MemberClaimRecord::decode(unbound_settlement.as_bytes()).is_err());
        // A staged set without the result body it binds, and a binding
        // whose Waking is not one, are refused whole.
        let bound = settlement.settlement_binding().unwrap();
        let quoted = |digests: &[ContentDigest]| {
            digests
                .iter()
                .map(|digest| format!("\"{digest}\""))
                .collect::<Vec<_>>()
                .join(",")
        };
        let without_result: Vec<ContentDigest> = staged
            .iter()
            .copied()
            .filter(|digest| *digest != bound.result().1)
            .collect();
        let short = text.replace(
            &format!("\"staged\":[{}]", quoted(staged)),
            &format!("\"staged\":[{}]", quoted(&without_result)),
        );
        assert_ne!(short, text);
        assert!(MemberClaimRecord::decode(short.as_bytes()).is_err());
        let not_a_waking = text.replace(
            &format!("\"waking\":\"{}\"", bound.waking()),
            "\"waking\":\"x\"",
        );
        assert_ne!(not_a_waking, text);
        assert!(MemberClaimRecord::decode(not_a_waking.as_bytes()).is_err());

        // A stop claim whose final record is not a `TerminalDisposition`.
        let fate = id(RecordKind::TerminalDisposition);
        let stop = MemberClaimRecord::stop(id(RecordKind::MemberClaim), owner, key(), member, fate)
            .unwrap();
        let stop_text = String::from_utf8(stop.to_canonical_bytes()).unwrap();
        let foreign_final =
            stop_text.replace(&fate.to_string(), &id(RecordKind::Activation).to_string());
        assert_ne!(foreign_final, stop_text);
        assert!(MemberClaimRecord::decode(foreign_final.as_bytes()).is_err());
    }
}
