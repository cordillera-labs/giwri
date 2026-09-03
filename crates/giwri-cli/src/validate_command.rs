//! `giwri validate`: parse and graph-validate one Ritual root document.

use crate::document_loading::Loaded;
use crate::identity_payload::{IdentityPayload, identity_payload};
use serde::{Deserialize, Serialize};

/// The `--json` payload of a successful `validate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatePayload {
    pub identity: IdentityPayload,
    pub summon_count: usize,
    pub edge_count: usize,
    pub entries: Vec<String>,
}

/// Builds the `validate` payload from an already-loaded and validated
/// document.
#[must_use]
pub fn validate_payload(loaded: &Loaded) -> ValidatePayload {
    ValidatePayload {
        identity: identity_payload(&loaded.identity, &loaded.graph),
        summon_count: loaded.graph.summons().len(),
        edge_count: loaded.graph.edges().len(),
        entries: loaded
            .graph
            .entries()
            .iter()
            .map(ToString::to_string)
            .collect(),
    }
}

/// The one-line human-readable summary of a successful `validate`.
#[must_use]
pub fn summary_line(payload: &ValidatePayload) -> String {
    format!(
        "valid: {} summon(s), {} edge(s), {} entry(ies) -- elaborated-graph {}",
        payload.summon_count,
        payload.edge_count,
        payload.entries.len(),
        payload.identity.elaborated_graph
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_loading::load;
    use std::io::Write as _;

    use giwri_definition::WORKED_EXAMPLE;

    fn loaded(text: &str) -> Loaded {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        load(file.path()).unwrap()
    }

    #[test]
    fn the_worked_examples_payload_reports_every_derived_count() {
        let payload = validate_payload(&loaded(WORKED_EXAMPLE));
        assert_eq!(payload.summon_count, 12);
        assert_eq!(payload.edge_count, 14);
        assert_eq!(payload.entries, vec!["fetch-sources".to_owned()]);
        assert!(payload.identity.normalized_fault_overlay.is_some());

        let line = summary_line(&payload);
        assert_eq!(
            line,
            format!(
                "valid: 12 summon(s), 14 edge(s), 1 entry(ies) -- elaborated-graph {}",
                payload.identity.elaborated_graph
            )
        );

        let json = serde_json::to_string(&payload).unwrap();
        let round_tripped: ValidatePayload = serde_json::from_str(&json).unwrap();
        assert_eq!(round_tripped, payload);
    }

    #[test]
    fn a_minimal_ritual_reports_zero_edges() {
        let text = concat!(
            "giwri_schema = \"0.3.0\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n"
        );
        let payload = validate_payload(&loaded(text));
        assert_eq!(payload.summon_count, 1);
        assert_eq!(payload.edge_count, 0);
    }
}
