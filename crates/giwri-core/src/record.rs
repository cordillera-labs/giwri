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
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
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
/// that a domain can mint for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordKind {
    Grimoire,
    RitualRevision,
    TetherResolution,
    Bloodline,
    BloodlineAdvance,
    GrimoireDerivation,
    GraphInstance,
    ExecutionContinuation,
    Activation,
    ResolvedInputSet,
    InputConflict,
    RuntimeResolution,
    RuntimeResolutionResult,
    Waking,
    WakingResult,
    ActivationResolution,
    TerminalDisposition,
    Capture,
    PublishAttempt,
}

impl RecordKind {
    /// Every record family, for exhaustive traversal and conformance checks.
    pub const ALL: [Self; 19] = [
        Self::Grimoire,
        Self::RitualRevision,
        Self::TetherResolution,
        Self::Bloodline,
        Self::BloodlineAdvance,
        Self::GrimoireDerivation,
        Self::GraphInstance,
        Self::ExecutionContinuation,
        Self::Activation,
        Self::ResolvedInputSet,
        Self::InputConflict,
        Self::RuntimeResolution,
        Self::RuntimeResolutionResult,
        Self::Waking,
        Self::WakingResult,
        Self::ActivationResolution,
        Self::TerminalDisposition,
        Self::Capture,
        Self::PublishAttempt,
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
            Self::ExecutionContinuation => "execution_continuation",
            Self::Activation => "activation",
            Self::ResolvedInputSet => "resolved_input_set",
            Self::InputConflict => "input_conflict",
            Self::RuntimeResolution => "runtime_resolution",
            Self::RuntimeResolutionResult => "runtime_resolution_result",
            Self::Waking => "waking",
            Self::WakingResult => "waking_result",
            Self::ActivationResolution => "activation_resolution",
            Self::TerminalDisposition => "terminal_disposition",
            Self::Capture => "capture",
            Self::PublishAttempt => "publish_attempt",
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

impl<'de> Deserialize<'de> for RecordKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(D::Error::custom)
    }
}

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

impl<'de> Deserialize<'de> for RecordId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(D::Error::custom)
    }
}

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
            (RecordKind::ExecutionContinuation, "execution_continuation"),
            (RecordKind::Activation, "activation"),
            (RecordKind::ResolvedInputSet, "resolved_input_set"),
            (RecordKind::InputConflict, "input_conflict"),
            (RecordKind::RuntimeResolution, "runtime_resolution"),
            (
                RecordKind::RuntimeResolutionResult,
                "runtime_resolution_result",
            ),
            (RecordKind::Waking, "waking"),
            (RecordKind::WakingResult, "waking_result"),
            (RecordKind::ActivationResolution, "activation_resolution"),
            (RecordKind::TerminalDisposition, "terminal_disposition"),
            (RecordKind::Capture, "capture"),
            (RecordKind::PublishAttempt, "publish_attempt"),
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
