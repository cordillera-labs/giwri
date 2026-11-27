//! `giwri validate`: parse and graph-validate one Ritual root document.

use crate::document_loading::{ConsumerDeclared, Loaded};
use crate::identity_payload::{IdentityPayload, identity_payload};
use giwri_grammar::CONSUMER_SCHEMA_VERSION;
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

/// The `--json` payload of a successful `validate` of a consumer-declared
/// Ritual.
///
/// It carries the 0.6 normalized-definition identity (schema-scoped: it never
/// equals a 0.5.1 one) and no elaborated-graph identity, which this surface
/// does not define.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumerValidatePayload {
    pub schema: String,
    pub definition_text: String,
    pub normalized_definition: String,
    pub normalized_fault_overlay: Option<String>,
    pub normalized_run_metadata: Option<String>,
    pub summon_count: usize,
    pub edge_count: usize,
    pub entries: Vec<String>,
}

/// Builds the payload of an accepted consumer-declared Ritual.
#[must_use]
pub fn consumer_validate_payload(declared: &ConsumerDeclared) -> ConsumerValidatePayload {
    let ritual = declared.ritual.ritual();
    let identity = &declared.identity;
    ConsumerValidatePayload {
        schema: CONSUMER_SCHEMA_VERSION.to_owned(),
        definition_text: identity.definition_text().to_string(),
        normalized_definition: identity.normalized_definition().to_string(),
        normalized_fault_overlay: identity
            .normalized_fault_overlay()
            .map(|digest| digest.to_string()),
        normalized_run_metadata: identity
            .normalized_run_metadata()
            .map(|digest| digest.to_string()),
        summon_count: ritual.summons.len(),
        edge_count: declared.ritual.edges().len(),
        entries: ritual.entries.iter().map(ToString::to_string).collect(),
    }
}

/// The one-line human-readable summary of an accepted consumer-declared Ritual.
#[must_use]
pub fn consumer_summary_line(payload: &ConsumerValidatePayload) -> String {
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
    use crate::document_loading::{Validated, load, load_for_validation};
    use std::io::Write as _;

    use giwri_grammar::WORKED_EXAMPLE;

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
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n"
        );
        let payload = validate_payload(&loaded(text));
        assert_eq!(payload.summon_count, 1);
        assert_eq!(payload.edge_count, 0);
    }

    #[test]
    fn a_consumer_declared_ritual_reports_its_normalized_identity_and_no_elaborated_one() {
        let text = concat!(
            "giwri_schema = \"0.6.0\"\n",
            "[ritual]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.runtime.local]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[metadata]\nnote = \"x\"\n",
            "[fault_overlay]\nroot_seed = \"b7f2\"\nderivation = \"giwri-fault-prng-v1\"\n",
        );
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        let mut payload = None;
        if let Validated::ConsumerDeclared(declared) = load_for_validation(file.path()).unwrap() {
            payload = Some(consumer_validate_payload(&declared));
        }
        let payload = payload.unwrap();
        assert_eq!(
            consumer_summary_line(&payload),
            "valid: schema 0.6.0, 1 summon(s), 0 edge(s), 1 entry(ies)"
        );
        assert!(payload.normalized_fault_overlay.is_some());
        assert!(payload.normalized_run_metadata.is_some());
        assert_eq!(payload.entries, vec!["only".to_owned()]);
        let json = serde_json::to_string(&payload).unwrap();
        assert!(
            payload
                .normalized_definition
                .starts_with("normalized-definition:b3:")
        );
        assert!(!json.contains("elaborated_graph"));
        assert_eq!(
            serde_json::from_str::<ConsumerValidatePayload>(&json).unwrap(),
            payload
        );
    }
}
