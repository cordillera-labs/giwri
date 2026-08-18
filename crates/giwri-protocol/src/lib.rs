//! Versioned machine-readable protocol types for GIWRI.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

/// Stable envelope around successful machine-readable GIWRI output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineEnvelope<T> {
    pub protocol_version: u32,
    pub payload: T,
}

impl<T> MachineEnvelope<T> {
    #[must_use]
    pub const fn new(payload: T) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            payload,
        }
    }
}

/// Stable machine-readable error payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineError {
    pub code: String,
    pub message: String,
}

impl MachineError {
    #[must_use]
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// Stable envelope around a machine-readable GIWRI error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineErrorEnvelope {
    pub protocol_version: u32,
    pub error: MachineError,
}

impl MachineErrorEnvelope {
    #[must_use]
    pub fn new(error: MachineError) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_has_a_fixed_protocol_version_and_stable_shape() {
        let envelope = MachineEnvelope::new("bones");
        assert_eq!(envelope.protocol_version, 1);
        assert_eq!(envelope.payload, "bones");
        assert_eq!(
            serde_json::to_string(&envelope).unwrap(),
            r#"{"protocol_version":1,"payload":"bones"}"#
        );
        assert_eq!(
            serde_json::from_str::<MachineEnvelope<String>>(
                r#"{"protocol_version":1,"payload":"bones"}"#
            )
            .unwrap(),
            MachineEnvelope::new("bones".to_owned())
        );
    }

    #[test]
    fn error_envelope_has_a_fixed_protocol_version_and_stable_shape() {
        let error = MachineError::new(
            "engine_reserved_authority",
            "workflow bindings cannot acquire engine-reserved authority",
        );
        assert_eq!(error.code, "engine_reserved_authority");
        assert_eq!(
            error.message,
            "workflow bindings cannot acquire engine-reserved authority"
        );

        let envelope = MachineErrorEnvelope::new(error.clone());
        assert_eq!(envelope.protocol_version, 1);
        assert_eq!(envelope.error, error);
        assert_eq!(
            serde_json::to_string(&envelope).unwrap(),
            r#"{"protocol_version":1,"error":{"code":"engine_reserved_authority","message":"workflow bindings cannot acquire engine-reserved authority"}}"#
        );
        assert_eq!(
            serde_json::from_str::<MachineErrorEnvelope>(
                r#"{"protocol_version":1,"error":{"code":"engine_reserved_authority","message":"workflow bindings cannot acquire engine-reserved authority"}}"#
            )
            .unwrap(),
            envelope
        );
    }
}
