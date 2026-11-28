//! The rendered digest strings every JSON payload carries, shared by
//! `validate` and `inspect`.
//!
//! Field names here are part of the CLI's `--json` surface. That surface is
//! deliberately unfrozen (see the crate documentation), but its shape is
//! still shared code so `validate` and `inspect` cannot drift into two
//! different spellings of the same four digests.

use giwri_ritual::{DocumentIdentity, ValidatedRitual, elaborated_graph_digest};
use serde::{Deserialize, Serialize};

/// The four content identities of one Ritual root document, rendered as
/// their canonical `domain:algorithm:hex` strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityPayload {
    pub definition_text: String,
    pub normalized_definition: String,
    pub normalized_fault_overlay: Option<String>,
    pub normalized_run_metadata: Option<String>,
    pub elaborated_graph: String,
}

/// The four document identities alone, on either authored surface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentDigests {
    pub definition_text: String,
    pub normalized_definition: String,
    pub normalized_fault_overlay: Option<String>,
    pub normalized_run_metadata: Option<String>,
}

impl DocumentDigests {
    /// Renders `identity`'s four digests.
    #[must_use]
    pub fn of(identity: &DocumentIdentity) -> Self {
        Self {
            definition_text: identity.definition_text().to_string(),
            normalized_definition: identity.normalized_definition().to_string(),
            normalized_fault_overlay: identity
                .normalized_fault_overlay()
                .map(|digest| digest.to_string()),
            normalized_run_metadata: identity
                .normalized_run_metadata()
                .map(|digest| digest.to_string()),
        }
    }
}

/// Renders `identity` and the elaborated graph digest `graph` describes.
#[must_use]
pub fn identity_payload(identity: &DocumentIdentity, graph: &ValidatedRitual) -> IdentityPayload {
    let DocumentDigests {
        definition_text,
        normalized_definition,
        normalized_fault_overlay,
        normalized_run_metadata,
    } = DocumentDigests::of(identity);
    IdentityPayload {
        definition_text,
        normalized_definition,
        normalized_fault_overlay,
        normalized_run_metadata,
        elaborated_graph: elaborated_graph_digest(graph).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    );

    #[test]
    fn identity_payload_renders_present_and_absent_digests() {
        let (identity, document) = DocumentIdentity::compute(MINIMAL).unwrap();
        let graph = ValidatedRitual::validate(document.ritual).unwrap();

        let payload = identity_payload(&identity, &graph);
        assert!(payload.definition_text.starts_with("definition-text:b3:"));
        assert!(
            payload
                .normalized_definition
                .starts_with("normalized-definition:b3:")
        );
        assert_eq!(payload.normalized_fault_overlay, None);
        assert_eq!(payload.normalized_run_metadata, None);
        assert!(payload.elaborated_graph.starts_with("elaborated-graph:b3:"));

        let json = serde_json::to_string(&payload).unwrap();
        let round_tripped: IdentityPayload = serde_json::from_str(&json).unwrap();
        assert_eq!(round_tripped, payload);
    }
}
