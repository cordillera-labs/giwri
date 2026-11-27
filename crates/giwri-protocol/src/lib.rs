//! Versioned machine-readable protocol types for GIWRI.

use serde::{Deserialize, Serialize};

mod overlay;
mod topology;
pub use overlay::*;
pub use topology::*;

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
///
/// `warnings` carries the same conditions the success envelope would have
/// carried: a warning is about the invocation's inputs, not about whether the
/// command went on to succeed, so a failure must not swallow it. It is
/// omitted entirely when empty, so an error reported with no warnings keeps
/// exactly the shape it had before warnings existed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineErrorEnvelope {
    pub protocol_version: u32,
    pub error: MachineError,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<MachineWarning>,
}

impl MachineErrorEnvelope {
    #[must_use]
    pub fn new(error: MachineError) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            error,
            warnings: Vec::new(),
        }
    }

    /// The same envelope, carrying warnings collected before the command
    /// failed.
    #[must_use]
    pub fn with_warnings(error: MachineError, warnings: Vec<MachineWarning>) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            error,
            warnings,
        }
    }
}

/// One authoritative execution fact, rendered for NDJSON streaming.
///
/// An [`EventEnvelope`] is emitted only *after* the fact it reports has
/// finalized in the store: it is a rendering of an already-recorded fact,
/// never a second authority racing the record itself. `kind` names which
/// stable class of fact this is (for example `waking_launched`,
/// `waking_terminal`, `activation_resolved`, `terminal`) and `detail` carries
/// that fact's own machine-readable shape, so the outer envelope stays
/// uniform while the inner detail varies by event kind. `protocol_version`
/// and the warnings-omitted-when-empty discipline mirror [`MachineEnvelope`]
/// exactly, so a consumer parsing NDJSON lines and a consumer parsing the
/// terminal `--json` envelope share one mental model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventEnvelope<T> {
    pub protocol_version: u32,
    pub kind: String,
    pub detail: T,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<MachineWarning>,
}

impl<T> EventEnvelope<T> {
    #[must_use]
    pub fn new(kind: impl Into<String>, detail: T) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            kind: kind.into(),
            detail,
            warnings: Vec::new(),
        }
    }

    /// The same event, carrying warnings observed alongside it.
    #[must_use]
    pub fn with_warnings(
        kind: impl Into<String>,
        detail: T,
        warnings: Vec<MachineWarning>,
    ) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            kind: kind.into(),
            detail,
            warnings,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_envelope_has_a_fixed_protocol_version_and_a_kind_tag() {
        let event = EventEnvelope::new("waking_terminal", "bones");
        assert_eq!(event.protocol_version, 1);
        assert_eq!(event.kind, "waking_terminal");
        assert_eq!(event.detail, "bones");
        assert_eq!(
            serde_json::to_string(&event).unwrap(),
            r#"{"protocol_version":1,"kind":"waking_terminal","detail":"bones"}"#
        );
    }

    #[test]
    fn event_envelope_warnings_are_carried_and_omitted_when_empty() {
        let warning = MachineWarning::new("code", "loc", "message");
        let event = EventEnvelope::with_warnings("terminal", "bones", vec![warning.clone()]);
        assert_eq!(event.warnings, vec![warning]);
        assert_eq!(
            serde_json::to_string(&event).unwrap(),
            concat!(
                r#"{"protocol_version":1,"kind":"terminal","detail":"bones","#,
                r#""warnings":[{"code":"code","location":"loc","message":"message"}]}"#
            )
        );
        assert_eq!(
            serde_json::to_string(&EventEnvelope::with_warnings(
                "terminal",
                "bones",
                Vec::new()
            ))
            .unwrap(),
            r#"{"protocol_version":1,"kind":"terminal","detail":"bones"}"#,
            "an event with no warnings carries no warnings array"
        );
    }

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
            "exclude_covered_by_exclude",
            "capture.exclude[1]",
            "exclude 'docs/x/' is already covered by exclude 'docs/' and removes nothing further",
        );
        assert_eq!(warning.code, "exclude_covered_by_exclude");
        assert_eq!(warning.location, "capture.exclude[1]");

        let envelope = MachineEnvelope::with_warnings("bones", vec![warning.clone()]);
        assert_eq!(envelope.warnings, vec![warning]);
        assert_eq!(
            serde_json::to_string(&envelope).unwrap(),
            concat!(
                r#"{"protocol_version":1,"payload":"bones","warnings":["#,
                r#"{"code":"exclude_covered_by_exclude","location":"capture.exclude[1]","#,
                r#""message":"exclude 'docs/x/' is already covered by exclude 'docs/' and removes nothing further"}]}"#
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

    #[test]
    fn error_envelope_warnings_survive_the_failure_and_are_omitted_when_empty() {
        let warning = MachineWarning::new(
            "exclude_covered_by_exclude",
            "capture.exclude[0]",
            "exclude 'docs/x/' is already covered by exclude 'docs/' and removes nothing further",
        );
        let error = MachineError::new("syntax", "giwri.toml: invalid TOML");

        let envelope = MachineErrorEnvelope::with_warnings(error.clone(), vec![warning.clone()]);
        assert_eq!(envelope.warnings, vec![warning]);
        assert_eq!(
            serde_json::to_string(&envelope).unwrap(),
            concat!(
                r#"{"protocol_version":1,"error":{"code":"syntax","#,
                r#""message":"giwri.toml: invalid TOML"},"warnings":["#,
                r#"{"code":"exclude_covered_by_exclude","location":"capture.exclude[0]","#,
                r#""message":"exclude 'docs/x/' is already covered by exclude 'docs/' and removes nothing further"}]}"#
            )
        );
        assert_eq!(
            serde_json::from_str::<MachineErrorEnvelope>(
                &serde_json::to_string(&envelope).unwrap()
            )
            .unwrap(),
            envelope
        );

        assert_eq!(
            serde_json::to_string(&MachineErrorEnvelope::with_warnings(error, Vec::new())).unwrap(),
            r#"{"protocol_version":1,"error":{"code":"syntax","message":"giwri.toml: invalid TOML"}}"#,
            "an error reported with no warnings is byte-identical to before"
        );
    }
}
