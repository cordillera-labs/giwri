//! The four content identities an authored Ritual root document carries.
//!
//! The document snapshot and the per-domain normalized identities are
//! different identity roles, not two spellings of one thing:
//!
//! - the **document snapshot** digests the whole root document's raw bytes
//!   under `definition-text`. It is provenance evidence and execution-pinning
//!   material: byte-identical text has identical identity, and any edit at all
//!   — a comment, a reflowed table — produces a new snapshot;
//! - each **normalized domain digest** is that domain's content identity,
//!   taken over the RFC 8785 bytes of its canonical record under its own
//!   digest domain.
//!
//! Because the domains are normalized independently, a change confined to
//! descriptive metadata or to fault configuration produces a new snapshot
//! without producing a new Ritual content identity, and a formatting-only edit
//! produces a new snapshot without changing any normalized identity at all.
//! Divergence reporting is correspondingly two-level: a working file may be
//! textually diverged while semantically identical, and the two conditions are
//! distinguishable by construction.
//!
//! A domain that is absent from the document has no record and therefore no
//! identity in its domain — absence is not an empty record.

use crate::canonical_json::CanonicalJson;
use crate::document::RitualDocument;
use crate::document_normalization::{
    NormalizationError, normalized_fault_overlay_record, normalized_ritual_record,
    normalized_run_metadata_record,
};
use giwri_core::{ContentDigest, DigestDomain};

/// The content identities of one authored Ritual root document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentIdentity {
    definition_text: ContentDigest,
    normalized_definition: ContentDigest,
    normalized_fault_overlay: Option<ContentDigest>,
    normalized_run_metadata: Option<ContentDigest>,
}

impl DocumentIdentity {
    /// Computes the four identities of `document`, whose exact authored bytes
    /// are `text`.
    ///
    /// `document` must be the parse of `text`: the snapshot identity is taken
    /// over the bytes given here, and the normalized identities over the
    /// parsed domains, so passing an unrelated pair would record a snapshot
    /// that does not carry the content it claims.
    ///
    /// # Errors
    ///
    /// Returns [`NormalizationError`] when a domain holds a value with no
    /// canonical JSON representation — a metadata datetime, a non-finite
    /// number, or an integer outside the exactly representable range.
    pub fn compute(text: &str, document: &RitualDocument) -> Result<Self, NormalizationError> {
        let normalized_fault_overlay = match &document.fault_overlay {
            Some(overlay) => Some(digest_of(
                DigestDomain::NormalizedFaultOverlay,
                &normalized_fault_overlay_record(overlay)?,
            )),
            None => None,
        };
        let normalized_run_metadata = match &document.metadata {
            Some(metadata) => Some(digest_of(
                DigestDomain::NormalizedRunMetadata,
                &normalized_run_metadata_record(metadata)?,
            )),
            None => None,
        };

        Ok(Self {
            definition_text: ContentDigest::compute(DigestDomain::DefinitionText, text.as_bytes()),
            normalized_definition: digest_of(
                DigestDomain::NormalizedDefinition,
                &normalized_ritual_record(document),
            ),
            normalized_fault_overlay,
            normalized_run_metadata,
        })
    }

    /// The exact authored bytes of the whole root document.
    #[must_use]
    pub const fn definition_text(&self) -> ContentDigest {
        self.definition_text
    }

    /// The content identity of the `[ritual]` domain.
    #[must_use]
    pub const fn normalized_definition(&self) -> ContentDigest {
        self.normalized_definition
    }

    /// The content identity of the `[fault_overlay]` domain, absent for an
    /// unfaulted Ritual.
    #[must_use]
    pub const fn normalized_fault_overlay(&self) -> Option<ContentDigest> {
        self.normalized_fault_overlay
    }

    /// The content identity of the `[metadata]` domain, absent when the
    /// document declares none.
    #[must_use]
    pub const fn normalized_run_metadata(&self) -> Option<ContentDigest> {
        self.normalized_run_metadata
    }
}

fn digest_of(domain: DigestDomain, record: &CanonicalJson) -> ContentDigest {
    ContentDigest::compute(domain, &record.to_canonical_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::tests::WORKED_EXAMPLE;
    use crate::fault_overlay::{FaultOverlay, FaultRule};
    use crate::name::Name;

    fn identity(text: &str) -> DocumentIdentity {
        DocumentIdentity::compute(text, &RitualDocument::parse(text).unwrap()).unwrap()
    }

    /// The canonical authoring style of the surface documentation.
    const KEYED_STYLE: &str = concat!(
        "ritual_schema = \"0.0.1\"\n",
        "\n",
        "[ritual]\n",
        "name = \"styled\"\n",
        "entries = [\"build\", \"lint\"]\n",
        "\n",
        "[ritual.summon.build]\n",
        "command = [\"make\", \"build\"]\n",
        "binding = [\n",
        "  { kind = \"output\", path = \"/dist/\" },\n",
        "]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "\n",
        "[ritual.summon.lint]\n",
        "command = [\"make\", \"lint\"]\n"
    );

    /// The same definition authored in every style the surface permits:
    /// comments, reordered tables, reordered keys, a set written in another
    /// order, array-of-tables instead of inline tables, and different
    /// whitespace throughout.
    const EXPANDED_STYLE: &str = concat!(
        "ritual_schema = \"0.0.1\"\n",
        "\n",
        "# The bones remember the graph, not the formatting.\n",
        "\n",
        "[ritual.summon.lint]\n",
        "command = [\"make\",   \"lint\"]\n",
        "\n",
        "[ritual]\n",
        "entries = [\n",
        "  \"lint\",   # a declared root set, not a sequence\n",
        "  \"build\",\n",
        "]\n",
        "name = \"styled\"\n",
        "\n",
        "[ritual.summon.build]\n",
        "command = [ \"make\",\n",
        "            \"build\" ]\n",
        "slots.artifacts = { kind = \"tree\", path = \"/dist/\" }\n",
        "\n",
        "[[ritual.summon.build.binding]]\n",
        "kind = \"output\"\n",
        "path = \"/dist/\"\n"
    );

    fn with_metadata(text: &str, body: &str) -> String {
        format!("{text}\n[metadata]\n{body}\n")
    }

    /// Authoring style is not identity: the snapshot changes, the normalized
    /// identity does not.
    #[test]
    fn authoring_style_changes_the_snapshot_but_not_the_normalized_identity() {
        let keyed = identity(KEYED_STYLE);
        let expanded = identity(EXPANDED_STYLE);

        assert_eq!(
            keyed.normalized_definition(),
            expanded.normalized_definition(),
            "normalization erases comments, formatting, and table/key ordering"
        );
        assert_ne!(
            keyed.definition_text(),
            expanded.definition_text(),
            "the snapshot preserves the exact bytes the author had"
        );
        assert_eq!(
            keyed.definition_text(),
            identity(KEYED_STYLE).definition_text(),
            "byte-identical text has identical identity"
        );

        assert_eq!(
            keyed.definition_text().domain(),
            DigestDomain::DefinitionText
        );
        assert_eq!(
            keyed.normalized_definition().domain(),
            DigestDomain::NormalizedDefinition
        );
    }

    /// DB-INV-02: semantic domains are independently normalized, so a change
    /// confined to descriptive metadata does not mutate the Ritual revision.
    #[test]
    fn a_metadata_only_edit_leaves_the_ritual_identity_untouched() {
        let baseline = identity(&with_metadata(KEYED_STYLE, "condition = \"baseline\""));
        let edited = identity(&with_metadata(KEYED_STYLE, "condition = \"treatment\""));

        assert_eq!(
            baseline.normalized_definition(),
            edited.normalized_definition(),
            "DB-INV-02: metadata cannot reach the Ritual's content identity"
        );
        assert_ne!(
            baseline.normalized_run_metadata(),
            edited.normalized_run_metadata()
        );
        assert_ne!(
            baseline.definition_text(),
            edited.definition_text(),
            "the document snapshot still records that the file changed"
        );
        assert_eq!(
            baseline.normalized_run_metadata().unwrap().domain(),
            DigestDomain::NormalizedRunMetadata
        );
    }

    /// The converse: an edit to the functional definition does not disturb the
    /// descriptive domain's identity.
    #[test]
    fn a_ritual_edit_leaves_the_metadata_identity_untouched() {
        let baseline = identity(&with_metadata(KEYED_STYLE, "condition = \"baseline\""));
        let edited = identity(&with_metadata(
            &KEYED_STYLE.replace("[\"make\", \"lint\"]", "[\"make\", \"lint\", \"--strict\"]"),
            "condition = \"baseline\"",
        ));

        assert_eq!(
            baseline.normalized_run_metadata(),
            edited.normalized_run_metadata()
        );
        assert_ne!(
            baseline.normalized_definition(),
            edited.normalized_definition(),
            "argv content is semantic"
        );
    }

    /// DB-INV-04: the fault overlay carries its own lineage, and an unfaulted
    /// Ritual has no identity in that domain at all.
    #[test]
    fn an_absent_domain_has_no_identity_and_a_faulted_one_is_separate() {
        let unfaulted = identity(KEYED_STYLE);
        assert_eq!(unfaulted.normalized_fault_overlay(), None);
        assert_eq!(unfaulted.normalized_run_metadata(), None);

        let overlay = concat!(
            "\n[fault_overlay]\n",
            "fault_overlay_schema = \"0.0.1\"\n",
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
            "definition-text:b3:151e1bf2cf12ef0f825419b62b0af750767533662263ec7d906cc63288486fb9"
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

    #[test]
    fn a_domain_with_no_canonical_form_refuses_to_produce_an_identity() {
        let text = with_metadata(KEYED_STYLE, "started_at = 2026-08-23T10:00:00Z");
        let document = RitualDocument::parse(&text).unwrap();
        let rejected = DocumentIdentity::compute(&text, &document).unwrap_err();
        assert_eq!(rejected.location(), "metadata.started_at");

        let mut faulted = RitualDocument::parse(KEYED_STYLE).unwrap();
        faulted.fault_overlay = Some(FaultOverlay {
            schema_version: faulted.schema_version,
            root_seed: "b7f2".to_owned(),
            derivation: "giwri-fault-prng-v1".to_owned(),
            rules: vec![FaultRule {
                target: Name::new("build").unwrap(),
                family: "process-kill".to_owned(),
                probability: f64::NAN,
            }],
        });
        let rejected = DocumentIdentity::compute(KEYED_STYLE, &faulted).unwrap_err();
        assert_eq!(rejected.location(), "fault_overlay.rule[0].probability");
    }

    #[test]
    fn identities_are_plain_comparable_values() {
        let identity = identity(KEYED_STYLE);
        let copied = identity;
        assert_eq!(copied, identity);
        assert!(format!("{identity:?}").contains("definition_text"));
    }
}
