//! Versioned machine-readable protocol types for GIWRI.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

/// Stable envelope around machine-readable GIWRI output.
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
}
