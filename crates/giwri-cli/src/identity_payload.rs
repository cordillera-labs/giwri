//! The rendered digest strings a document's JSON payload carries.
//!
//! Field names here are part of the CLI's `--json` surface. That surface is
//! deliberately unfrozen (see the crate documentation), but its shape is
//! still shared code so no two payloads drift into two different spellings
//! of the same four digests.

use giwri_ritual::DocumentIdentity;
use serde::{Deserialize, Serialize};

/// The four content identities of one Ritual root document, rendered as
/// their canonical `domain:algorithm:hex` strings.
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

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    );

    #[test]
    fn document_digests_render_present_and_absent_digests() {
        let (identity, _) = DocumentIdentity::compute(MINIMAL).unwrap();

        let payload = DocumentDigests::of(&identity);
        assert!(payload.definition_text.starts_with("definition-text:b3:"));
        assert!(
            payload
                .normalized_definition
                .starts_with("normalized-definition:b3:")
        );
        assert_eq!(payload.normalized_fault_overlay, None);
        assert_eq!(payload.normalized_run_metadata, None);

        let json = serde_json::to_string(&payload).unwrap();
        let round_tripped: DocumentDigests = serde_json::from_str(&json).unwrap();
        assert_eq!(round_tripped, payload);
    }
}
