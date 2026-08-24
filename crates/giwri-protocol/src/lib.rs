//! Versioned machine-readable protocol types for GIWRI.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

/// Stable machine-readable warning payload: a located condition that is valid
/// and therefore never fails a command, but that a caller should still see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineWarning {
    pub code: String,
    pub location: String,
    pub message: String,
}

impl MachineWarning {
    #[must_use]
    pub fn new(
        code: impl Into<String>,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            location: location.into(),
            message: message.into(),
        }
    }
}

/// Stable envelope around successful machine-readable GIWRI output.
///
/// `warnings` is omitted entirely when empty, so a command that reports none
/// keeps exactly the shape it had before warnings existed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineEnvelope<T> {
    pub protocol_version: u32,
    pub payload: T,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<MachineWarning>,
}

impl<T> MachineEnvelope<T> {
    #[must_use]
    pub const fn new(payload: T) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            payload,
            warnings: Vec::new(),
        }
    }

    /// The same envelope, carrying warnings that did not fail the command.
    #[must_use]
    pub const fn with_warnings(payload: T, warnings: Vec<MachineWarning>) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            payload,
            warnings,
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
    fn envelope_warnings_are_carried_beside_the_payload_and_omitted_when_empty() {
        let warning = MachineWarning::new(
            "exclude_refines_no_include",
            "capture.exclude[1]",
            "exclude 'docs/' refines no include pattern and narrows nothing",
        );
        assert_eq!(warning.code, "exclude_refines_no_include");
        assert_eq!(warning.location, "capture.exclude[1]");

        let envelope = MachineEnvelope::with_warnings("bones", vec![warning.clone()]);
        assert_eq!(envelope.warnings, vec![warning]);
        assert_eq!(
            serde_json::to_string(&envelope).unwrap(),
            concat!(
                r#"{"protocol_version":1,"payload":"bones","warnings":["#,
                r#"{"code":"exclude_refines_no_include","location":"capture.exclude[1]","#,
                r#""message":"exclude 'docs/' refines no include pattern and narrows nothing"}]}"#
            )
        );
        assert_eq!(
            serde_json::from_str::<MachineEnvelope<String>>(
                r#"{"protocol_version":1,"payload":"bones"}"#
            )
            .unwrap()
            .warnings,
            vec![]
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
