//! `UUIDv7` identities for independently created durable historical facts.
//!
//! Every independently created durable observation or event receives its own
//! opaque `UUIDv7`. Child identities are generated independently rather than
//! derived from parent identities, and relationships between observations are
//! explicit records. UUID ordering is useful for indexing/locality only; it is
//! never authoritative causal, scheduler, fan-out, recurrence, or lineage
//! order.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

/// Error returned when a value is not a valid observation identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObservationIdError {
    MalformedUuid,
    NotVersion7,
}

impl fmt::Display for ObservationIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedUuid => f.write_str("observation identity must be a valid UUID"),
            Self::NotVersion7 => f.write_str("observation identity must be a version 7 UUID"),
        }
    }
}

impl std::error::Error for ObservationIdError {}

/// Canonical `UUIDv7` check shared by every durable identity in the crate.
pub(crate) fn validate_observation_uuid(value: Uuid) -> Result<Uuid, ObservationIdError> {
    if value.get_version_num() == 7 {
        Ok(value)
    } else {
        Err(ObservationIdError::NotVersion7)
    }
}

/// Canonical textual `UUIDv7` parse shared by every durable identity.
pub(crate) fn parse_observation_uuid(value: &str) -> Result<Uuid, ObservationIdError> {
    let parsed = Uuid::parse_str(value).map_err(|_| ObservationIdError::MalformedUuid)?;
    validate_observation_uuid(parsed)
}

macro_rules! define_observation_id {
    ($name:ident) => {
        #[doc = concat!("`UUIDv7` identity for the independently created `", stringify!($name), "` observation.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Uuid);

        impl $name {
            /// Generates a fresh identity for an independently created
            /// observation. Two generated identities are always distinct, even
            /// when every semantic field of the observations they identify
            /// happens to match.
            #[must_use]
            pub fn generate() -> Self {
                Self(Uuid::now_v7())
            }

            /// Adopts the exact identity of a copied observation.
            ///
            /// # Errors
            ///
            /// Returns [`ObservationIdError::NotVersion7`] when `value` is not
            /// a version 7 UUID.
            pub fn from_uuid(value: Uuid) -> Result<Self, ObservationIdError> {
                validate_observation_uuid(value).map(Self)
            }

            #[must_use]
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl FromStr for $name {
            type Err = ObservationIdError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                parse_observation_uuid(value).map(Self)
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.collect_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                value.parse().map_err(D::Error::custom)
            }
        }
    };
}

define_observation_id!(GraphInstanceId);
define_observation_id!(ExecutionContinuationId);
define_observation_id!(ActivationId);
define_observation_id!(WakingId);
define_observation_id!(ExpansionInstanceId);
define_observation_id!(MappedOccurrenceId);
define_observation_id!(GateId);
define_observation_id!(AttentionId);
define_observation_id!(ExecutorInstanceId);
define_observation_id!(WorkflowLineageId);
define_observation_id!(DefinitionRevisionId);
define_observation_id!(CaptureObservationId);
define_observation_id!(PromotionEventId);
define_observation_id!(IntermentEventId);
define_observation_id!(ResurrectionEventId);
define_observation_id!(PublishAttemptId);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_generation_never_collides() {
        let mut replica_a: Vec<ActivationId> = (0..512).map(|_| ActivationId::generate()).collect();
        let replica_b: Vec<ActivationId> = (0..512).map(|_| ActivationId::generate()).collect();

        replica_a.extend(&replica_b);
        let mut all = replica_a;
        all.sort();
        let before = all.len();
        all.dedup();
        assert_eq!(all.len(), before);

        for id in all {
            assert_eq!(id.as_uuid().get_version_num(), 7);
        }
    }

    #[test]
    fn copied_observations_retain_identity_exactly() {
        let original = WakingId::generate();
        let transported = original.to_string();

        let copy: WakingId = transported.parse().unwrap();
        assert_eq!(copy, original);
        assert_eq!(WakingId::from_uuid(original.as_uuid()).unwrap(), original);

        let independent = WakingId::generate();
        assert_ne!(independent, original);
    }

    #[test]
    fn generated_identities_are_time_prefix_sortable() {
        let earlier = GraphInstanceId::generate();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let later = GraphInstanceId::generate();
        assert!(earlier < later);
    }

    #[test]
    fn observation_ids_serialize_as_canonical_uuid_strings() {
        let id = ExpansionInstanceId::generate();
        let encoded = serde_json::to_string(&id).unwrap();
        assert_eq!(encoded, format!("\"{id}\""));
        assert_eq!(
            serde_json::from_str::<ExpansionInstanceId>(&encoded).unwrap(),
            id
        );
    }

    #[test]
    fn parsing_rejects_malformed_and_wrong_version_identities() {
        assert_eq!(
            "not-a-uuid".parse::<GraphInstanceId>(),
            Err(ObservationIdError::MalformedUuid)
        );

        let v4: Uuid = "16fd2706-8baf-433b-82eb-8c7fada847da".parse().unwrap();
        assert_eq!(
            v4.to_string().parse::<GraphInstanceId>(),
            Err(ObservationIdError::NotVersion7)
        );
        assert_eq!(
            GraphInstanceId::from_uuid(v4),
            Err(ObservationIdError::NotVersion7)
        );
        assert_eq!(
            GraphInstanceId::from_uuid(Uuid::nil()),
            Err(ObservationIdError::NotVersion7)
        );

        let malformed = serde_json::from_str::<ActivationId>("\"nope\"").unwrap_err();
        assert!(
            malformed
                .to_string()
                .contains("observation identity must be a valid UUID")
        );
        let wrong_version = serde_json::from_str::<ActivationId>(&format!("\"{v4}\"")).unwrap_err();
        assert!(
            wrong_version
                .to_string()
                .contains("observation identity must be a version 7 UUID")
        );
        let not_a_string = serde_json::from_str::<ActivationId>("42").unwrap_err();
        assert!(not_a_string.to_string().contains("invalid type"));
    }

    #[test]
    fn every_reserved_observation_namespace_generates_version_7() {
        assert_eq!(GraphInstanceId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(
            ExecutionContinuationId::generate()
                .as_uuid()
                .get_version_num(),
            7
        );
        assert_eq!(ActivationId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(WakingId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(
            ExpansionInstanceId::generate().as_uuid().get_version_num(),
            7
        );
        assert_eq!(
            MappedOccurrenceId::generate().as_uuid().get_version_num(),
            7
        );
        assert_eq!(GateId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(AttentionId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(
            ExecutorInstanceId::generate().as_uuid().get_version_num(),
            7
        );
        assert_eq!(WorkflowLineageId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(
            DefinitionRevisionId::generate().as_uuid().get_version_num(),
            7
        );
        assert_eq!(
            CaptureObservationId::generate().as_uuid().get_version_num(),
            7
        );
        assert_eq!(PromotionEventId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(IntermentEventId::generate().as_uuid().get_version_num(), 7);
        assert_eq!(
            ResurrectionEventId::generate().as_uuid().get_version_num(),
            7
        );
        assert_eq!(PublishAttemptId::generate().as_uuid().get_version_num(), 7);
    }

    #[test]
    fn observation_id_errors_are_precise() {
        assert_eq!(
            ObservationIdError::MalformedUuid.to_string(),
            "observation identity must be a valid UUID"
        );
        assert_eq!(
            ObservationIdError::NotVersion7.to_string(),
            "observation identity must be a version 7 UUID"
        );
    }
}
