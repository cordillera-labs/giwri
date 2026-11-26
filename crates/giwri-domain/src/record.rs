//! Durable record identity shared by every authoritative record family.
//!
//! Every independently created durable historical fact receives its own opaque
//! `UUIDv7` identity. A [`RecordId`] pairs that identity with the closed
//! [`RecordKind`] naming the record family it belongs to, so a registry can
//! resolve a record identity to its canonical record body without a family
//! inventing a private identity scheme. The record body itself is an ordinary
//! immutable content-addressed value; the record identity answers *which
//! historical fact is this*, never *which bytes encode it*.

use crate::ObservationIdError;
use crate::observation::{parse_observation_uuid, validate_observation_uuid};
use serde::{Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

/// Error returned when a value is not a valid durable record identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordIdError {
    MissingKindSeparator,
    UnknownKind,
    MalformedUuid,
    NotVersion7,
}

impl fmt::Display for RecordIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKindSeparator => {
                f.write_str("record identity must be written as `kind:uuid`")
            }
            Self::UnknownKind => f.write_str("unknown record kind keyword"),
            Self::MalformedUuid => f.write_str("record identity must be a valid UUID"),
            Self::NotVersion7 => f.write_str("record identity must be a version 7 UUID"),
        }
    }
}

impl std::error::Error for RecordIdError {}

impl From<ObservationIdError> for RecordIdError {
    fn from(value: ObservationIdError) -> Self {
        match value {
            ObservationIdError::MalformedUuid => Self::MalformedUuid,
            ObservationIdError::NotVersion7 => Self::NotVersion7,
        }
    }
}

/// The closed set of durable record families.
///
/// The set is deliberately closed: a new authoritative record family is an
/// architecture decision that extends this enumeration, never an open string
/// that a domain can mint for itself. It is also complete over the accepted
/// V1 persistence model rather than over what any one milestone has
/// implemented: every independently created authoritative observation that
/// `docs/record-registry-semantics.md` admits to the `RecordRegistry` —
/// history, execution, mapped expansion, Capture/Publish, and the
/// Promotion/Interment/Resurrection lifecycle — already has its family here,
/// so a later milestone extends bodies, never this vocabulary, to persist
/// what the model already accepted. Two families are additive *annotations*
/// admitted after the fact — [`Self::BoundaryFailure`] and
/// [`Self::StdioFragment`] — and [`Self::ReuseDecision`] is the third, added
/// because substitution answers a question no other family can be asked: a
/// hit records no `Waking`, so there is nothing else for the explanation to
/// hang on. The test below cross-checks that every
/// reserved observation identity in [`crate::observation`] is either one of
/// these families or is explicitly not a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordKind {
    Grimoire,
    RitualRevision,
    TetherResolution,
    Bloodline,
    BloodlineAdvance,
    GrimoireDerivation,
    GraphInstance,
    /// Effective typed invocation values admitted before entry eligibility.
    InvocationValues,
    /// One bounded recurrence entry visit and its exact carried values.
    LoopVisit,
    /// One coordinator decision selecting a set of control edges.
    RouteDecision,
    /// One admitted control edge and its exact successor path.
    EdgeObligation,
    /// One durable AND-join decision scoped to a fork cohort and visit.
    JoinDecision,
    /// One closed realized path leaf in a continuation outcome projection.
    TerminalOccurrence,
    ExecutionContinuation,
    Activation,
    ResolvedInputSet,
    InputConflict,
    RuntimeResolution,
    RuntimeResolutionResult,
    ExpansionInstance,
    MappedOccurrence,
    Waking,
    WakingResult,
    ActivationResolution,
    TerminalDisposition,
    Capture,
    PublishAttempt,
    Promotion,
    Interment,
    Resurrection,
    /// The durable detail of one boundary Capture/Publish crossing that did
    /// not resolve. Additive beside the `TerminalDisposition` that governs the
    /// frontier: annotation, never control.
    BoundaryFailure,
    /// Whatever a Waking's own streams had said by the time the engine lost the
    /// ability to observe its outcome. Additive beside the terminal fact that
    /// is *absent*: annotation, never control, and never able to make an
    /// ambiguous Waking a known one.
    StdioFragment,
    /// What exact-reuse planning decided for one Activation, and why.
    ///
    /// Minted only where no other record can state the answer: a substitution
    /// hit, which has no `Waking` at all, and an `exact` miss, whose `Waking`
    /// records that a miss happened and cannot record which eligibility test
    /// refused. A Summon declaring `reuse = never` mints none — its absence
    /// beside the resolved keyword is the whole explanation.
    ReuseDecision,
    /// The evaluated consumer predicate and its selected admission frontier.
    AdmissionDecision,
    /// A loop's exhausted final visit and the decision point that reached it.
    Exhaustion,
    /// A fail-fast cohort stop for one scoped group occurrence.
    GroupStop,
    /// A concurrency group occurrence's order-free cohort result.
    GroupResult,
    /// A launch, cancel, stop, or settlement claim on one fail-fast member.
    MemberClaim,
}

impl RecordKind {
    /// Every record family, for exhaustive traversal and conformance checks.
    pub const ALL: [Self; 38] = [
        Self::Grimoire,
        Self::RitualRevision,
        Self::TetherResolution,
        Self::Bloodline,
        Self::BloodlineAdvance,
        Self::GrimoireDerivation,
        Self::GraphInstance,
        Self::InvocationValues,
        Self::LoopVisit,
        Self::RouteDecision,
        Self::EdgeObligation,
        Self::JoinDecision,
        Self::TerminalOccurrence,
        Self::ExecutionContinuation,
        Self::Activation,
        Self::ResolvedInputSet,
        Self::InputConflict,
        Self::RuntimeResolution,
        Self::RuntimeResolutionResult,
        Self::ExpansionInstance,
        Self::MappedOccurrence,
        Self::Waking,
        Self::WakingResult,
        Self::ActivationResolution,
        Self::TerminalDisposition,
        Self::Capture,
        Self::PublishAttempt,
        Self::Promotion,
        Self::Interment,
        Self::Resurrection,
        Self::BoundaryFailure,
        Self::StdioFragment,
        Self::ReuseDecision,
        Self::AdmissionDecision,
        Self::Exhaustion,
        Self::GroupStop,
        Self::GroupResult,
        Self::MemberClaim,
    ];

    /// Returns the stable canonical keyword naming this record family.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Grimoire => "grimoire",
            Self::RitualRevision => "ritual_revision",
            Self::TetherResolution => "tether_resolution",
            Self::Bloodline => "bloodline",
            Self::BloodlineAdvance => "bloodline_advance",
            Self::GrimoireDerivation => "grimoire_derivation",
            Self::GraphInstance => "graph_instance",
            Self::InvocationValues => "invocation_values",
            Self::LoopVisit => "loop_visit",
            Self::RouteDecision => "route_decision",
            Self::EdgeObligation => "edge_obligation",
            Self::JoinDecision => "join_decision",
            Self::TerminalOccurrence => "terminal_occurrence",
            Self::ExecutionContinuation => "execution_continuation",
            Self::Activation => "activation",
            Self::ResolvedInputSet => "resolved_input_set",
            Self::InputConflict => "input_conflict",
            Self::RuntimeResolution => "runtime_resolution",
            Self::RuntimeResolutionResult => "runtime_resolution_result",
            Self::ExpansionInstance => "expansion_instance",
            Self::MappedOccurrence => "mapped_occurrence",
            Self::Waking => "waking",
            Self::WakingResult => "waking_result",
            Self::ActivationResolution => "activation_resolution",
            Self::TerminalDisposition => "terminal_disposition",
            Self::Capture => "capture",
            Self::PublishAttempt => "publish_attempt",
            Self::Promotion => "promotion",
            Self::Interment => "interment",
            Self::Resurrection => "resurrection",
            Self::BoundaryFailure => "boundary_failure",
            Self::StdioFragment => "stdio_fragment",
            Self::ReuseDecision => "reuse_decision",
            Self::AdmissionDecision => "admission_decision",
            Self::Exhaustion => "exhaustion",
            Self::GroupStop => "group_stop",
            Self::GroupResult => "group_result",
            Self::MemberClaim => "member_claim",
        }
    }
}

impl fmt::Display for RecordKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

impl FromStr for RecordKind {
    type Err = RecordIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.keyword() == value)
            .ok_or(RecordIdError::UnknownKind)
    }
}

impl Serialize for RecordKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.keyword())
    }
}

deserialize_from_string!(RecordKind);

/// Durable identity of one authoritative record: its family plus its `UUIDv7`.
///
/// Two record identities are equal only when both the family and the UUID
/// match, so copied observations reconverge idempotently while independently
/// created facts stay distinct. No ordering is derived from the embedded UUID
/// time; that time exists for storage locality alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecordId {
    kind: RecordKind,
    uuid: Uuid,
}

impl RecordId {
    /// Generates a fresh identity for an independently created record.
    #[must_use]
    pub fn generate(kind: RecordKind) -> Self {
        Self {
            kind,
            uuid: Uuid::now_v7(),
        }
    }

    /// Adopts the exact identity of a copied record.
    ///
    /// # Errors
    ///
    /// Returns [`RecordIdError::NotVersion7`] when `uuid` is not a version 7
    /// UUID.
    pub fn new(kind: RecordKind, uuid: Uuid) -> Result<Self, RecordIdError> {
        let uuid = validate_observation_uuid(uuid)?;
        Ok(Self { kind, uuid })
    }

    #[must_use]
    pub const fn kind(&self) -> RecordKind {
        self.kind
    }

    #[must_use]
    pub const fn as_uuid(&self) -> Uuid {
        self.uuid
    }
}

impl fmt::Display for RecordId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.keyword(), self.uuid)
    }
}

impl FromStr for RecordId {
    type Err = RecordIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (kind, uuid) = value
            .split_once(':')
            .ok_or(RecordIdError::MissingKindSeparator)?;
        Ok(Self {
            kind: kind.parse()?,
            uuid: parse_observation_uuid(uuid)?,
        })
    }
}

impl Serialize for RecordId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(self)
    }
}

deserialize_from_string!(RecordId);

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn record_kinds_are_a_closed_set_with_stable_keywords() {
        let cases = [
            (RecordKind::Grimoire, "grimoire"),
            (RecordKind::RitualRevision, "ritual_revision"),
            (RecordKind::TetherResolution, "tether_resolution"),
            (RecordKind::Bloodline, "bloodline"),
            (RecordKind::BloodlineAdvance, "bloodline_advance"),
            (RecordKind::GrimoireDerivation, "grimoire_derivation"),
            (RecordKind::GraphInstance, "graph_instance"),
            (RecordKind::InvocationValues, "invocation_values"),
            (RecordKind::LoopVisit, "loop_visit"),
            (RecordKind::RouteDecision, "route_decision"),
            (RecordKind::EdgeObligation, "edge_obligation"),
            (RecordKind::JoinDecision, "join_decision"),
            (RecordKind::TerminalOccurrence, "terminal_occurrence"),
            (RecordKind::ExecutionContinuation, "execution_continuation"),
            (RecordKind::Activation, "activation"),
            (RecordKind::ResolvedInputSet, "resolved_input_set"),
            (RecordKind::InputConflict, "input_conflict"),
            (RecordKind::RuntimeResolution, "runtime_resolution"),
            (
                RecordKind::RuntimeResolutionResult,
                "runtime_resolution_result",
            ),
            (RecordKind::ExpansionInstance, "expansion_instance"),
            (RecordKind::MappedOccurrence, "mapped_occurrence"),
            (RecordKind::Waking, "waking"),
            (RecordKind::WakingResult, "waking_result"),
            (RecordKind::ActivationResolution, "activation_resolution"),
            (RecordKind::TerminalDisposition, "terminal_disposition"),
            (RecordKind::Capture, "capture"),
            (RecordKind::PublishAttempt, "publish_attempt"),
            (RecordKind::Promotion, "promotion"),
            (RecordKind::Interment, "interment"),
            (RecordKind::Resurrection, "resurrection"),
            (RecordKind::BoundaryFailure, "boundary_failure"),
            (RecordKind::StdioFragment, "stdio_fragment"),
            (RecordKind::ReuseDecision, "reuse_decision"),
            (RecordKind::AdmissionDecision, "admission_decision"),
            (RecordKind::Exhaustion, "exhaustion"),
            (RecordKind::GroupStop, "group_stop"),
            (RecordKind::GroupResult, "group_result"),
            (RecordKind::MemberClaim, "member_claim"),
        ];

        assert_eq!(cases.len(), RecordKind::ALL.len());
        for (kind, keyword) in cases {
            assert!(RecordKind::ALL.contains(&kind));
            assert_eq!(kind.keyword(), keyword);
            assert_eq!(kind.to_string(), keyword);
            assert_eq!(keyword.parse::<RecordKind>().unwrap(), kind);
            assert_eq!(
                serde_json::to_string(&kind).unwrap(),
                format!("\"{keyword}\"")
            );
            assert_eq!(
                serde_json::from_str::<RecordKind>(&format!("\"{keyword}\"")).unwrap(),
                kind
            );
        }
    }

    /// Every reserved observation identity is accounted for: either it names
    /// a durable record family that has a `RecordKind`, or it is explicitly
    /// not a registry record and says why. The inventory is read from the
    /// source of `observation.rs` so that reserving a new identity there
    /// without deciding its registry standing here fails this test, rather
    /// than leaving `ALL` complete only over what happened to be listed.
    #[test]
    fn every_reserved_observation_identity_has_a_registry_standing() {
        enum Standing {
            Family(RecordKind),
            NotARecord(&'static str),
        }
        let standing = [
            (
                "GraphInstanceId",
                Standing::Family(RecordKind::GraphInstance),
            ),
            (
                "ExecutionContinuationId",
                Standing::Family(RecordKind::ExecutionContinuation),
            ),
            ("ActivationId", Standing::Family(RecordKind::Activation)),
            ("WakingId", Standing::Family(RecordKind::Waking)),
            (
                "ExpansionInstanceId",
                Standing::Family(RecordKind::ExpansionInstance),
            ),
            (
                "MappedOccurrenceId",
                Standing::Family(RecordKind::MappedOccurrence),
            ),
            (
                "GateId",
                Standing::NotARecord(
                    "a gate is a scheduling condition on an Activation, observed through the \
                     Activation's own records rather than as an authoritative fact of its own",
                ),
            ),
            (
                "AttentionId",
                Standing::NotARecord(
                    "an attention request is an operator-facing signal, never history",
                ),
            ),
            (
                "ExecutorInstanceId",
                Standing::NotARecord(
                    "an executor identity is provenance carried by records, not a record",
                ),
            ),
            (
                "CaptureObservationId",
                Standing::Family(RecordKind::Capture),
            ),
            ("PromotionEventId", Standing::Family(RecordKind::Promotion)),
            ("IntermentEventId", Standing::Family(RecordKind::Interment)),
            (
                "ResurrectionEventId",
                Standing::Family(RecordKind::Resurrection),
            ),
            (
                "PublishAttemptId",
                Standing::Family(RecordKind::PublishAttempt),
            ),
        ];

        let reserved: Vec<&str> = include_str!("observation.rs")
            .lines()
            .filter_map(|line| {
                line.strip_prefix("define_observation_id!(")
                    .and_then(|rest| rest.strip_suffix(");"))
            })
            .collect();
        assert!(
            !reserved.is_empty(),
            "the inventory must be read from the real declarations"
        );
        for identity in &reserved {
            assert!(
                standing.iter().any(|(name, _)| name == identity),
                "{identity} is reserved in observation.rs but has no registry standing here"
            );
        }
        for (name, standing) in &standing {
            assert!(
                reserved.contains(name),
                "{name} is classified here but no longer reserved in observation.rs"
            );
            if let Standing::Family(kind) = standing {
                assert!(RecordKind::ALL.contains(kind));
            }
            if let Standing::NotARecord(reason) = standing {
                assert_ne!(*reason, "");
            }
        }
    }

    #[test]
    fn unknown_record_keywords_are_rejected() {
        assert_eq!(
            "ledger_entry".parse::<RecordKind>(),
            Err(RecordIdError::UnknownKind)
        );
        assert_eq!("".parse::<RecordKind>(), Err(RecordIdError::UnknownKind));
        let unknown = serde_json::from_str::<RecordKind>("\"ledger_entry\"").unwrap_err();
        assert!(unknown.to_string().contains("unknown record kind"));
        assert!(serde_json::from_str::<RecordKind>("7").is_err());
    }

    #[test]
    fn record_identities_require_version_7_uuids() {
        let generated = RecordId::generate(RecordKind::Waking);
        assert_eq!(generated.kind(), RecordKind::Waking);
        assert_eq!(generated.as_uuid().get_version_num(), 7);

        let v4: Uuid = "16fd2706-8baf-433b-82eb-8c7fada847da".parse().unwrap();
        assert_eq!(
            RecordId::new(RecordKind::Waking, v4),
            Err(RecordIdError::NotVersion7)
        );
        assert_eq!(
            RecordId::new(RecordKind::Capture, Uuid::nil()),
            Err(RecordIdError::NotVersion7)
        );
        assert_eq!(
            RecordId::new(RecordKind::Capture, generated.as_uuid()).unwrap(),
            RecordId::new(RecordKind::Capture, generated.as_uuid()).unwrap()
        );
    }

    #[test]
    fn record_identities_pair_kind_and_uuid_in_one_canonical_form() {
        let id = RecordId::generate(RecordKind::RitualRevision);
        let rendered = id.to_string();
        assert_eq!(rendered, format!("ritual_revision:{}", id.as_uuid()));

        assert_eq!(rendered.parse::<RecordId>().unwrap(), id);
        let encoded = serde_json::to_string(&id).unwrap();
        assert_eq!(encoded, format!("\"{rendered}\""));
        assert_eq!(serde_json::from_str::<RecordId>(&encoded).unwrap(), id);

        let same_uuid_other_kind = RecordId::new(RecordKind::Bloodline, id.as_uuid()).unwrap();
        assert_ne!(same_uuid_other_kind, id);
        assert_ne!(RecordId::generate(RecordKind::RitualRevision), id);
    }

    #[test]
    fn admission_decision_identity_has_its_own_family_keyword() {
        let id = RecordId::generate(RecordKind::AdmissionDecision);
        assert_eq!(
            id.to_string(),
            format!("admission_decision:{}", id.as_uuid())
        );
        assert_eq!(id.to_string().parse::<RecordId>().unwrap(), id);
        assert_eq!(
            "admission_decision".parse::<RecordKind>(),
            Ok(RecordKind::AdmissionDecision)
        );
    }

    #[test]
    fn exhaustion_identity_has_its_own_family_keyword() {
        let id = RecordId::generate(RecordKind::Exhaustion);
        assert_eq!(id.to_string(), format!("exhaustion:{}", id.as_uuid()));
        assert_eq!(id.to_string().parse::<RecordId>().unwrap(), id);
        assert_eq!(
            "exhaustion".parse::<RecordKind>(),
            Ok(RecordKind::Exhaustion)
        );
    }

    #[test]
    fn group_stop_identity_has_its_own_family_keyword() {
        let id = RecordId::generate(RecordKind::GroupStop);
        assert_eq!(id.to_string(), format!("group_stop:{}", id.as_uuid()));
        assert_eq!(id.to_string().parse::<RecordId>().unwrap(), id);
        assert_eq!(
            "group_stop".parse::<RecordKind>(),
            Ok(RecordKind::GroupStop)
        );
    }

    #[test]
    fn record_identity_parsing_rejects_malformed_input() {
        assert_eq!(
            "no-separator".parse::<RecordId>(),
            Err(RecordIdError::MissingKindSeparator)
        );
        assert_eq!(
            "ledger_entry:16fd2706-8baf-433b-82eb-8c7fada847da".parse::<RecordId>(),
            Err(RecordIdError::UnknownKind)
        );
        assert_eq!(
            "waking:not-a-uuid".parse::<RecordId>(),
            Err(RecordIdError::MalformedUuid)
        );
        assert_eq!(
            "waking:16fd2706-8baf-433b-82eb-8c7fada847da".parse::<RecordId>(),
            Err(RecordIdError::NotVersion7)
        );

        let malformed = serde_json::from_str::<RecordId>("\"waking:nope\"").unwrap_err();
        assert!(malformed.to_string().contains("valid UUID"));
        assert!(serde_json::from_str::<RecordId>("42").is_err());
    }

    #[test]
    fn record_identity_errors_are_precise() {
        assert_eq!(
            RecordIdError::MissingKindSeparator.to_string(),
            "record identity must be written as `kind:uuid`"
        );
        assert_eq!(
            RecordIdError::UnknownKind.to_string(),
            "unknown record kind keyword"
        );
        assert_eq!(
            RecordIdError::MalformedUuid.to_string(),
            "record identity must be a valid UUID"
        );
        assert_eq!(
            RecordIdError::NotVersion7.to_string(),
            "record identity must be a version 7 UUID"
        );
    }
}
