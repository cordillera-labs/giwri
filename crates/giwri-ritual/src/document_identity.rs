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

use crate::consumer_normalization::normalized_document_record;
use crate::document_normalization::{
    NormalizationError, normalized_fault_overlay_record, normalized_run_metadata_record,
};
use giwri_domain::CanonicalJson;
use giwri_domain::{ContentDigest, DigestDomain};
use giwri_grammar::{ConsumerRitualDocument, DefinitionError, DomainSchemas, FaultOverlay};
use std::fmt;

/// The version of the one normalizer this build has
/// ([`normalized_consumer_ritual_record`]): the authored surface it
/// implements, which a `RitualRevision` records as its normalization schema.
///
/// A revision recorded under any other schema cannot be re-derived by this
/// build, and verification says so rather than guessing.
pub const NORMALIZATION_SCHEMA: &str = giwri_grammar::SCHEMA_VERSION;

/// Why one authored text has no identity.
///
/// Identity is taken over a document, so the text must first be a document:
/// [`DocumentIdentity::compute`] parses and digests as one act, and this is
/// the union of the two rejections that act can produce.
#[derive(Debug, Clone, PartialEq)]
pub enum IdentityError {
    /// The text is not a well-formed Ritual root document.
    Definition(DefinitionError),
    /// A domain holds a value with no canonical form.
    Normalization(NormalizationError),
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Definition(error) => write!(f, "{error}"),
            Self::Normalization(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for IdentityError {}

/// The content identities of one authored Ritual root document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentIdentity {
    definition_text: ContentDigest,
    normalized_definition: ContentDigest,
    normalized_fault_overlay: Option<ContentDigest>,
    normalized_run_metadata: Option<ContentDigest>,
}

impl DocumentIdentity {
    /// Parses `text` and computes the four identities of the document it
    /// spells, returning both.
    ///
    /// The parse happens here rather than in the caller because the snapshot
    /// identity is taken over these bytes while the normalized identities are
    /// taken over their parse. Were both supplied by a caller, one file's text
    /// could be paired with another file's parse, and the recorded snapshot
    /// would not carry the content it claims. One entry point taking one text
    /// makes that pairing unspellable, and the returned document is the parse
    /// the identities were taken over, so no caller parses twice.
    ///
    /// The normalized definition carries the Ritual domain's version inside
    /// the digested bytes, so normalized identities are scoped to the schema
    /// they were taken under: a Bloodline spanning a schema change records the
    /// change rather than matching across it.
    ///
    /// # Errors
    ///
    /// Returns [`IdentityError::Definition`] when `text` is not a well-formed
    /// Ritual root document, and [`IdentityError::Normalization`] when a
    /// domain holds a value with no canonical JSON representation — a metadata
    /// datetime, a non-finite number, an integer outside the exactly
    /// representable range, or a cohort threshold beyond it.
    pub fn compute(text: &str) -> Result<(Self, ConsumerRitualDocument), IdentityError> {
        let document = ConsumerRitualDocument::parse(text).map_err(IdentityError::Definition)?;
        let normalized = normalized_identities(&document).map_err(IdentityError::Normalization)?;
        let identity = Self {
            definition_text: ContentDigest::compute(DigestDomain::DefinitionText, text.as_bytes()),
            normalized_definition: normalized.definition,
            normalized_fault_overlay: normalized.unchanged.fault_overlay,
            normalized_run_metadata: normalized.unchanged.run_metadata,
        };
        Ok((identity, document))
    }

    /// The authored-surface version whose normalization produced these
    /// identities: the version a `RitualRevision` records as its
    /// normalization schema ([`NORMALIZATION_SCHEMA`]).
    #[must_use]
    pub const fn normalization_schema(&self) -> &'static str {
        NORMALIZATION_SCHEMA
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

/// The identities of the two domains beside the Ritual domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnchangedIdentities {
    fault_overlay: Option<ContentDigest>,
    run_metadata: Option<ContentDigest>,
}

/// The identities taken over a parse alone, with no authored text in reach.
struct NormalizedIdentities {
    definition: ContentDigest,
    unchanged: UnchangedIdentities,
}

/// Digests each present domain's canonical record.
///
/// Nothing here takes the authored text, so the domain identities cannot be
/// taken over one document while the snapshot is taken over another.
fn normalized_identities(
    document: &ConsumerRitualDocument,
) -> Result<NormalizedIdentities, NormalizationError> {
    Ok(NormalizedIdentities {
        unchanged: unchanged_identities(
            &document.schemas,
            document.fault_overlay.as_ref(),
            document.metadata.as_ref(),
        )?,
        definition: digest_of(
            DigestDomain::NormalizedDefinition,
            &normalized_document_record(document)?,
        ),
    })
}

fn unchanged_identities(
    schemas: &DomainSchemas,
    fault_overlay: Option<&FaultOverlay>,
    metadata: Option<&toml::Table>,
) -> Result<UnchangedIdentities, NormalizationError> {
    let fault_overlay = match fault_overlay {
        Some(overlay) => Some(digest_of(
            DigestDomain::NormalizedFaultOverlay,
            &normalized_fault_overlay_record(schemas, overlay)?,
        )),
        None => None,
    };
    let run_metadata = match metadata {
        Some(metadata) => Some(digest_of(
            DigestDomain::NormalizedRunMetadata,
            &normalized_run_metadata_record(metadata)?,
        )),
        None => None,
    };
    Ok(UnchangedIdentities {
        fault_overlay,
        run_metadata,
    })
}

fn digest_of(domain: DigestDomain, record: &CanonicalJson) -> ContentDigest {
    ContentDigest::compute(domain, &record.to_canonical_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_names_the_one_normalizer_this_build_has() {
        let (identity, _) = DocumentIdentity::compute(KEYED_STYLE).unwrap();
        assert_eq!(identity.normalization_schema(), NORMALIZATION_SCHEMA);
        assert_eq!(NORMALIZATION_SCHEMA, giwri_grammar::SCHEMA_VERSION);
    }

    #[test]
    fn a_consumer_document_is_refused_like_any_other() {
        assert!(matches!(
            DocumentIdentity::compute("giwri_schema = "),
            Err(IdentityError::Definition(_))
        ));
        let dated = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nname = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\ncommand = [\"true\"]\n[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n"
        );
        assert!(matches!(
            DocumentIdentity::compute(dated),
            Err(IdentityError::Normalization(_))
        ));
        let overlay = dated
            .replace("[metadata]\nstarted_at = 2026-08-23T10:00:00Z", "[fault_overlay]\nroot_seed = \"b\"\nderivation = \"d\"\n[[fault_overlay.rule]]\ntarget = \"other\"\nfamily = \"f\"\nprobability = 0.5");
        assert!(matches!(
            DocumentIdentity::compute(&overlay),
            Err(IdentityError::Definition(_))
        ));
    }
    use giwri_grammar::Name;
    use giwri_grammar::WORKED_EXAMPLE;
    use giwri_grammar::{FaultOverlay, FaultRule};

    fn identity(text: &str) -> DocumentIdentity {
        DocumentIdentity::compute(text).unwrap().0
    }

    /// The canonical authoring style of the surface documentation.
    const KEYED_STYLE: &str = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"styled\"\n",
        "entries = [\"build\", \"lint\"]\n",
        "\n",
        "[ritual.summon.build]\n",
        "command = [\"make\", \"build\"]\n",
        "binding = [\n",
        "  { kind = \"create\", path = \"/dist/\" },\n",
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
        giwri_grammar::schema_line!(),
        "\n",
        "# The bones remember the graph, not the formatting.\n",
        "\n",
        "[ritual.summon.lint]\n",
        "command = [\"make\",   \"lint\"]\n",
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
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
        "kind = \"create\"\n",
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
    ///
    /// The `giwri_schema` `0.2.0` through `0.6.0` bumps were such decisions,
    /// and their shape is visible here: the definition text changed each time
    /// (the document declares a new constant), while the overlay and metadata
    /// digests below are byte-for-byte the ones taken under `0.0.1`. `0.6.0`
    /// replaced the worked example with the consumer-declared one and moved
    /// the Ritual domain to `0.4.0`, so it has a new normalized-definition
    /// digest while the overlay and metadata remain byte-identical.
    #[test]
    fn the_worked_example_pins_the_canonical_record_layout() {
        let identity = identity(WORKED_EXAMPLE);
        assert_eq!(
            identity.definition_text().to_string(),
            "definition-text:b3:c7234a4d16283a12699c2b51866927c478b91dbd47778dd59e72cc9920c10f2f"
        );
        assert_eq!(
            identity.normalized_definition().to_string(),
            "normalized-definition:b3:80b5640fef32d260d827c4b8624d6e3bcc27c402f737d916a70fd5a974feb45d"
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
        assert!(format!("{rejected:?}").contains("Normalization"));
    }

    /// A probability the authored surface rejects — the fault overlay's only
    /// number, and its only value that could lack a canonical form. No text
    /// reaches this branch, because parsing refuses a non-finite probability
    /// before an identity is ever taken; the branch is reached here through
    /// the parse-free helper, over a document built by hand.
    #[test]
    fn a_fault_overlay_with_no_canonical_form_refuses_to_produce_an_identity() {
        let mut faulted = ConsumerRitualDocument::parse(KEYED_STYLE).unwrap();
        faulted.fault_overlay = Some(FaultOverlay {
            root_seed: "b7f2".to_owned(),
            derivation: "giwri-fault-prng-v1".to_owned(),
            rules: vec![FaultRule {
                target: Name::new("build").unwrap(),
                family: "process-kill".to_owned(),
                probability: f64::NAN,
            }],
        });
        let rejected = normalized_identities(&faulted).err().unwrap();
        assert_eq!(rejected.location(), "fault_overlay.rule[0].probability");
    }

    /// The returned document is the parse the identities were taken over, so
    /// a caller never parses the same text twice to get both.
    #[test]
    fn computing_an_identity_yields_the_parse_it_was_taken_over() {
        let (computed, document) = DocumentIdentity::compute(WORKED_EXAMPLE).unwrap();
        assert_eq!(
            document,
            ConsumerRitualDocument::parse(WORKED_EXAMPLE).unwrap()
        );
        assert_eq!(computed, identity(WORKED_EXAMPLE));
    }

    #[test]
    fn identities_are_plain_comparable_values() {
        let identity = identity(KEYED_STYLE);
        let copied = identity;
        assert_eq!(copied, identity);
        assert!(format!("{identity:?}").contains("definition_text"));
    }
}

#[cfg(test)]
mod pinned_tests;
