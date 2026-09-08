use crate::{LogicalPath, ReservedNamespace};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Stable machine-readable error codes reserved by the core invariant layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidIdentifier,
    InvalidObservationId,
    InvalidContentDigest,
    InvalidLogicalPath,
    InvalidTreeRecord,
    EngineReservedAuthority,
}

/// Error returned when a workflow attempts to bind authority it cannot receive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingError {
    EngineReserved(ReservedNamespace),
    /// The named path lies beneath the engine-private root, which is
    /// structurally unavailable to workflows.
    EngineReservedPath(LogicalPath),
}

impl BindingError {
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::EngineReserved(_) | Self::EngineReservedPath(_) => {
                ErrorCode::EngineReservedAuthority
            }
        }
    }
}

impl fmt::Display for BindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EngineReserved(namespace) => {
                write!(
                    f,
                    "workflow bindings cannot acquire engine-reserved {namespace:?} authority"
                )
            }
            Self::EngineReservedPath(path) => {
                write!(
                    f,
                    "workflow bindings cannot acquire engine-reserved authority over '{path}'"
                )
            }
        }
    }
}

impl std::error::Error for BindingError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_have_stable_machine_names() {
        let cases = [
            (ErrorCode::InvalidIdentifier, "\"invalid_identifier\""),
            (
                ErrorCode::InvalidObservationId,
                "\"invalid_observation_id\"",
            ),
            (
                ErrorCode::InvalidContentDigest,
                "\"invalid_content_digest\"",
            ),
            (ErrorCode::InvalidLogicalPath, "\"invalid_logical_path\""),
            (ErrorCode::InvalidTreeRecord, "\"invalid_tree_record\""),
            (
                ErrorCode::EngineReservedAuthority,
                "\"engine_reserved_authority\"",
            ),
        ];

        for (code, encoded) in cases {
            assert_eq!(serde_json::to_string(&code).unwrap(), encoded);
            assert_eq!(serde_json::from_str::<ErrorCode>(encoded).unwrap(), code);
        }
    }

    #[test]
    fn binding_errors_are_stable_and_coded() {
        let error = BindingError::EngineReserved(ReservedNamespace::Provenance);
        assert_eq!(error.code(), ErrorCode::EngineReservedAuthority);
        assert_eq!(
            error.to_string(),
            "workflow bindings cannot acquire engine-reserved Provenance authority"
        );

        let path = LogicalPath::new(".giwri/store").unwrap();
        let refused = BindingError::EngineReservedPath(path);
        assert_eq!(refused.code(), ErrorCode::EngineReservedAuthority);
        assert_eq!(
            refused.to_string(),
            "workflow bindings cannot acquire engine-reserved authority over '.giwri/store'"
        );
    }
}
