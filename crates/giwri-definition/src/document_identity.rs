//! Domain-separated identities for one authored Ritual document.
//!
//! A whole raw document snapshot answers the exact-byte provenance question.
//! Independently normalized domain digests answer which maintained semantic
//! content changed. Neither identity is the revision observation identity: a
//! later persistence layer gives each independently created revision its own
//! UUIDv7 `DefinitionRevisionId` and points that observation at these content
//! identities.

use crate::document::RitualDocument;
use crate::document_normalization::{normalize_document, DocumentNormalizationError};
use crate::error::DefinitionError;
use giwri_core::{ContentDigest, DigestDomain};

/// Every content identity carried by one successfully parsed authored document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentIdentity {
    document: RitualDocument,
    definition_text: ContentDigest,
    normalized_definition: ContentDigest,
    normalized_fault_overlay: Option<ContentDigest>,
    normalized_run_metadata: Option<ContentDigest>,
}

impl DocumentIdentity {
    /// Parses one authored Ritual root document and computes every independent
    /// content identity over its frozen canonical representation.
    pub fn compute(text: &str) -> Result<Self, DocumentIdentityError> {
        let document = RitualDocument::parse(text).map_err(DocumentIdentityError::Definition)?;
        let normalized = normalize_document(&document).map_err(DocumentIdentityError::Normalization)?;
        let definition_text = ContentDigest::new(DigestDomain::DefinitionText, text.as_bytes());
        let normalized_definition = ContentDigest::new(
            DigestDomain::NormalizedDefinition,
            normalized.ritual().as_bytes(),
        );
        let normalized_fault_overlay = normalized.fault_overlay().map(|value| {
            ContentDigest::new(DigestDomain::NormalizedFaultOverlay, value.as_bytes())
        });
        let normalized_run_metadata = normalized.metadata().map(|value| {
            ContentDigest::new(DigestDomain::NormalizedRunMetadata, value.as_bytes())
        });

        Ok(Self {
            document,
            definition_text,
            normalized_definition,
            normalized_fault_overlay,
            normalized_run_metadata,
        })
    }

    /// The typed parse used to derive every normalized content identity.
    #[must_use]
    pub const fn document(&self) -> &RitualDocument {
        &self.document
    }

    /// Exact raw bytes of the whole root document under the `definition-text`
    /// digest domain.
    #[must_use]
    pub const fn definition_text(&self) -> &ContentDigest {
        &self.definition_text
    }

    /// Canonical explicitly-authored Ritual domain content.
    #[must_use]
    pub const fn normalized_definition(&self) -> &ContentDigest {
        &self.normalized_definition
    }

    /// Canonical fault-overlay domain content, absent when the authored domain
    /// is absent.
    #[must_use]
    pub const fn normalized_fault_overlay(&self) -> Option<&ContentDigest> {
        self.normalized_fault_overlay.as_ref()
    }

    /// Canonical descriptive run-metadata domain content, absent when the
    /// authored domain is absent.
    #[must_use]
    pub const fn normalized_run_metadata(&self) -> Option<&ContentDigest> {
        self.normalized_run_metadata.as_ref()
    }
}

/// A failure to turn authored text into all of its content identities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentIdentityError {
    /// The authored root document did not parse or validate as a typed document.
    Definition(DefinitionError),
    /// One parsed domain could not be represented in its canonical record.
    Normalization(DocumentNormalizationError),
}

impl std::fmt::Display for DocumentIdentityError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Definition(error) => error.fmt(formatter),
            Self::Normalization(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for DocumentIdentityError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worked_example::WORKED_EXAMPLE;

    const KEYED_STYLE: &str = r#"giwri_schema = "0.0.1"

[ritual]
name = "identity"
entries = ["build"]

[ritual.summon.build]
command = ["true"]
"#;

    const DOTTED_STYLE: &str = r#"giwri_schema = "0.0.1"
ritual.name = "identity"
ritual.entries = ["build"]
ritual.summon.build.command = ["true"]
"#;

    fn identity(text: &str) -> DocumentIdentity {
        DocumentIdentity::compute(text).unwrap()
    }

    fn with_metadata(base: &str, metadata: &str) -> String {
        format!("{base}\n[metadata]\n{metadata}\n")
    }

    /// Raw byte provenance and normalized semantic identity answer different
    /// questions: authoring style changes one but not the other.
    #[test]
    fn authoring_style_changes_the_snapshot_but_not_the_normalized_identity() {
        let keyed = identity(KEYED_STYLE);
        let dotted = identity(DOTTED_STYLE);

        assert_ne!(keyed.definition_text(), dotted.definition_text());
        assert_eq!(keyed.normalized_definition(), dotted.normalized_definition());
        assert_eq!(keyed.normalized_fault_overlay(), None);
        assert_eq!(dotted.normalized_fault_overlay(), None);
        assert_eq!(keyed.normalized_run_metadata(), None);
        assert_eq!(dotted.normalized_run_metadata(), None);
    }

    /// Metadata is independently maintained and never perturbs the Ritual
    /// content identity.
    #[test]
    fn a_metadata_only_edit_leaves_the_ritual_identity_untouched() {
        let first = identity(&with_metadata(KEYED_STYLE, "label = \"one\""));
        let second = identity(&with_metadata(KEYED_STYLE, "label = \"two\""));

        assert_eq!(first.normalized_definition(), second.normalized_definition());
        assert_ne!(
            first.normalized_run_metadata(),
            second.normalized_run_metadata()
        );
        assert_ne!(first.definition_text(), second.definition_text());
        assert_eq!(
            first.normalized_run_metadata().unwrap().domain(),
            DigestDomain::NormalizedRunMetadata
        );
    }

    /// A functional edit changes the Ritual domain and raw document bytes while
    /// leaving independently maintained metadata alone.
    #[test]
    fn a_ritual_edit_leaves_the_metadata_identity_untouched() {
        let first_text = with_metadata(KEYED_STYLE, "label = \"same\"");
        let second_text = with_metadata(
            &KEYED_STYLE.replace("command = [\"true\"]", "command = [\"false\"]"),
            "label = \"same\"",
        );
        let first = identity(&first_text);
        let second = identity(&second_text);

        assert_ne!(first.normalized_definition(), second.normalized_definition());
        assert_eq!(
            first.normalized_run_metadata(),
            second.normalized_run_metadata()
        );
        assert_ne!(first.definition_text(), second.definition_text());
    }

    /// Independently maintained fault configuration never perturbs the Ritual
    /// content identity either.
    #[test]
    fn an_absent_domain_has_no_identity_and_a_faulted_one_is_separate() {
        let unfaulted = identity(KEYED_STYLE);
        let overlay = concat!(
            "\n[fault_overlay]\n",
            "root_seed = \"b7f2\"\n",
            "derivation = \"giwri-fault-prng-v1\"\n",
            "[[fault_overlay.rule]]\n",
            "target = \"build\"\n",
            "family = \"process-kill\"\n",
            "probability = 0.05\n"
        );
        let faulted = identity(&format!("{KEYED_STYLE}{overlay}"));
        let refaulted = identity(&format!("{KEYED_STYLE}{}", overlay.replace("0.05", "0.25")));

        assert_eq!(
            faulted.normalized_definition(),
            unfaulted.normalized_definition(),
            "DB-INV-04: fault configuration is not the maintained Ritual"
        );
        assert_eq!(
            faulted.normalized_fault_overlay().unwrap().domain(),
            DigestDomain::NormalizedFaultOverlay
        );
        assert_ne!(
            faulted.normalized_fault_overlay(),
            refaulted.normalized_fault_overlay()
        );
        assert_eq!(
            faulted.normalized_definition(),
            refaulted.normalized_definition()
        );
    }

    /// A layout snapshot of the surface documentation's worked example. These
    /// digests pin canonical record layout version 1: they change only when
    /// the layout deliberately changes, and regenerating them is that
    /// decision.
    #[test]
    fn the_worked_example_pins_the_canonical_record_layout() {
        let identity = identity(WORKED_EXAMPLE);
        assert_eq!(
            identity.definition_text().to_string(),
            "definition-text:b3:4b76a3bb02d0ecceb9efe25be223881b5fc03faf4ab3a44c12933b648a6608eb"
        );
        assert_eq!(
            identity.normalized_definition().to_string(),
            "normalized-definition:b3:74e9ab27f47d4742d9766c8817f2e45f3e8bd4c52da01431ae150d561024058a"
        );
        assert_eq!(
            identity.normalized_fault_overlay().unwrap().to_string(),
            "normalized-fault-overlay:b3:7e19e68e12db8ad1f53a26a309866d72b9b5f34b3f17c7bbf85ff75d8edbca48"
        );
        assert_eq!(
            identity.normalized_run_metadata().unwrap().to_string(),
            "normalized-run-metadata:b3:ceb580ba8ba244d7768c7b0c647ad9346360701df33d85eed77af692af0d43de"
        );
    }

    /// Both ways one text can fail to have an identity, and the located
    /// rejection each produces.
    #[test]
    fn text_that_is_not_a_document_and_a_domain_with_no_canonical_form_have_no_identity() {
        let unparsed = DocumentIdentity::compute("giwri_schema = ").unwrap_err();
        assert!(format!("{unparsed:?}").starts_with("Definition"));
        assert!(unparsed.to_string().starts_with("ritual document: "));

        let text = with_metadata(KEYED_STYLE, "started_at = 2026-08-23T10:00:00Z");
        let rejected = DocumentIdentity::compute(&text).unwrap_err();
        assert!(format!("{rejected:?}").starts_with("Normalization"));
        assert!(rejected.to_string().starts_with("metadata.started_at: "));

        let cloned = rejected.clone();
        assert_eq!(cloned, rejected);
    }

    /// The value object itself is plain data that can cross API/storage
    /// boundaries without special behavior.
    #[test]
    fn identities_are_plain_comparable_values() {
        let first = identity(KEYED_STYLE);
        let second = first.clone();
        assert_eq!(first, second);
    }

    /// Computing an identity must expose the same parsed document that was
    /// digested, rather than forcing callers to parse the text twice and hope
    /// both passes are identical.
    #[test]
    fn computing_an_identity_yields_the_parse_it_was_taken_over() {
        let identity = identity(KEYED_STYLE);
        assert_eq!(identity.document(), &RitualDocument::parse(KEYED_STYLE).unwrap());
    }
}
