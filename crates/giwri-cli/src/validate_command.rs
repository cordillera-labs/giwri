//! `giwri validate`: parse and validate one Ritual root document.

use crate::document_loading::Loaded;
use crate::identity_payload::DocumentDigests;
use giwri_grammar::SCHEMA_VERSION;
use serde::{Deserialize, Serialize};

/// The `--json` payload of a successful `validate`.
///
/// It carries the normalized-definition identity, which is schema-scoped:
/// a Ritual on another authored schema has another digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatePayload {
    pub schema: String,
    /// The document's four identities, flattened into the payload.
    #[serde(flatten)]
    pub digests: DocumentDigests,
    pub summon_count: usize,
    pub edge_count: usize,
    pub entries: Vec<String>,
}

/// Builds the payload of an accepted Ritual.
#[must_use]
pub fn validate_payload(loaded: &Loaded) -> ValidatePayload {
    let ritual = loaded.ritual.ritual();
    ValidatePayload {
        schema: SCHEMA_VERSION.to_owned(),
        digests: DocumentDigests::of(&loaded.identity),
        summon_count: ritual.summons.len(),
        edge_count: loaded.ritual.edges().len(),
        entries: ritual.entries.iter().map(ToString::to_string).collect(),
    }
}

/// The one-line human-readable summary of an accepted Ritual.
#[must_use]
pub fn summary_line(payload: &ValidatePayload) -> String {
    format!(
        "valid: schema {}, {} summon(s), {} edge(s), {} entry(ies)",
        payload.schema,
        payload.summon_count,
        payload.edge_count,
        payload.entries.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_loading::load;
    use std::io::Write as _;

    #[test]
    fn a_ritual_reports_its_normalized_identity_and_no_elaborated_one() {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.runtime.local]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[metadata]\nnote = \"x\"\n",
            "[fault_overlay]\nroot_seed = \"b7f2\"\nderivation = \"giwri-fault-prng-v1\"\n",
        );
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        let payload = validate_payload(&load(file.path()).unwrap());
        assert_eq!(
            summary_line(&payload),
            format!(
                "valid: schema {}, 1 summon(s), 0 edge(s), 1 entry(ies)",
                giwri_grammar::SCHEMA_VERSION
            )
        );
        assert!(payload.digests.normalized_fault_overlay.is_some());
        assert!(payload.digests.normalized_run_metadata.is_some());
        assert_eq!(payload.entries, vec!["only".to_owned()]);
        let json = serde_json::to_string(&payload).unwrap();
        assert!(
            payload
                .digests
                .normalized_definition
                .starts_with("normalized-definition:b3:")
        );
        assert!(!json.contains("elaborated_graph"));
        assert!(
            json.contains("\"normalized_definition\":"),
            "the digests are flattened: {json}"
        );
        assert_eq!(
            serde_json::from_str::<ValidatePayload>(&json).unwrap(),
            payload
        );
    }
}
