//! The Ritual root document: three independently normalized domains, and the
//! one authored constant that says which surface they are written against.
//!
//! The domains are separate types because the table boundary *is* the domain
//! boundary. No key straddles them, descriptive metadata cannot reach the
//! functional definition, and the fault overlay carries its own lineage.
//!
//! An author declares one version, `giwri_schema`, and this module's table
//! maps it to the per-domain schema versions the engine actually applies. One
//! authored constant cannot name an invalid combination of domain versions,
//! and the domains still version separately underneath it.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::fault_overlay::FaultOverlay;
use crate::reader::{Result, TableReader, ValueReader, parse_document};
use crate::ritual::Ritual;
use std::fmt;

/// The only authored `giwri_schema` this build accepts.
///
/// The authored surface is versioned semantically: a release increments the
/// major, a breaking change to the surface the minor while the major is 0,
/// and a backward-compatible addition the patch. `1.0.0` is reserved for the
/// complete public release.
pub const SCHEMA_VERSION: &str = "0.0.1";

/// Error returned when an authored surface version is not a V1 semver
/// version string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaVersionError {
    /// Not exactly three dot-separated components.
    ComponentCount,
    EmptyComponent,
    NonDecimalComponent,
    LeadingZero,
    ComponentOutOfRange,
}

impl fmt::Display for SchemaVersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ComponentCount => {
                f.write_str("schema version must be written as '<major>.<minor>.<patch>'")
            }
            Self::EmptyComponent => f.write_str("schema version component must not be empty"),
            Self::NonDecimalComponent => {
                f.write_str("schema version component must be decimal digits only")
            }
            Self::LeadingZero => {
                f.write_str("schema version component must not carry a leading zero")
            }
            Self::ComponentOutOfRange => {
                f.write_str("schema version component does not fit a 64-bit number")
            }
        }
    }
}

impl std::error::Error for SchemaVersionError {}

/// The semantic version of one authored surface.
///
/// The accepted spelling is deliberately narrow: exactly three decimal
/// components, no leading zeros, and none of semver's pre-release or build
/// suffixes. A surface version is a coordination fact between an author and a
/// build, so every version has exactly one spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SchemaVersion {
    /// Parses `<major>.<minor>.<patch>`.
    ///
    /// # Errors
    ///
    /// Returns [`SchemaVersionError`] when `text` is not exactly three
    /// dot-separated decimal components without leading zeros.
    pub fn new(text: &str) -> std::result::Result<Self, SchemaVersionError> {
        let components: Vec<&str> = text.split('.').collect();
        let [major, minor, patch] = components.as_slice() else {
            return Err(SchemaVersionError::ComponentCount);
        };
        Ok(Self {
            major: component(major)?,
            minor: component(minor)?,
            patch: component(patch)?,
        })
    }
}

fn component(text: &str) -> std::result::Result<u64, SchemaVersionError> {
    if text.is_empty() {
        return Err(SchemaVersionError::EmptyComponent);
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SchemaVersionError::NonDecimalComponent);
    }
    if text.len() > 1 && text.starts_with('0') {
        return Err(SchemaVersionError::LeadingZero);
    }
    text.parse()
        .map_err(|_| SchemaVersionError::ComponentOutOfRange)
}

impl fmt::Display for SchemaVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The per-domain schema versions one authored `giwri_schema` selects.
///
/// The domains still version separately — a `giwri_schema` bump may move one
/// domain and leave the others exactly where they were — but an author never
/// spells the combination, so no document can name a combination this build
/// does not implement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomainSchemas {
    /// The `[ritual]` domain, and with it the Ritual root document surface.
    pub ritual: SchemaVersion,
    /// The `[fault_overlay]` domain, which has its own lineage.
    pub fault_overlay: SchemaVersion,
    /// The `giwri.toml` project configuration surface.
    pub project: SchemaVersion,
}

/// Every authored `giwri_schema` this build accepts, and the per-domain
/// schema versions each one selects.
///
/// This table is the only statement of the mapping. Rows are append-only
/// history: a published row's domain versions are frozen, because they are
/// what already-computed normalized identities were taken under. Adding a row
/// is how a new authored constant enters, and a row that moves only one
/// domain leaves every other domain's identities byte-identical by
/// construction.
///
/// The table is history, not an acceptance list: it records what each
/// published constant selected, and a build accepts exactly the newest row —
/// see [`read_schema_version`].
const SCHEMA_TABLE: &[(&str, DomainSchemas)] = &[(
    "0.0.1",
    DomainSchemas {
        ritual: SchemaVersion {
            major: 0,
            minor: 0,
            patch: 1,
        },
        fault_overlay: SchemaVersion {
            major: 0,
            minor: 0,
            patch: 1,
        },
        project: SchemaVersion {
            major: 0,
            minor: 0,
            patch: 1,
        },
    },
)];

/// The domain versions [`SCHEMA_VERSION`] selects: the newest row of
/// [`SCHEMA_TABLE`], resolved at compile time.
///
/// That the newest row is the one [`SCHEMA_VERSION`] names is pinned by
/// `the_schema_table_pins_what_each_authored_version_selects`, so the accepted
/// version's resolution needs no runtime search and cannot fail.
const CURRENT_SCHEMAS: DomainSchemas = SCHEMA_TABLE[SCHEMA_TABLE.len() - 1].1;

/// Reads and validates the authored `giwri_schema`, returning it with the
/// per-domain versions it selects.
///
/// Acceptance is equality with [`SCHEMA_VERSION`], never membership in
/// [`SCHEMA_TABLE`]. The table's earlier rows are the frozen record of what
/// each already-published constant selected — they are history a build reads,
/// not a list of authored versions it still runs — so adding a row must never
/// widen what this build accepts.
///
/// The caller supplies the entry rather than the key, so a rejection is
/// located at the key the author actually wrote in the file at hand.
pub(crate) fn read_schema_version(
    entry: &ValueReader<'_>,
) -> Result<(SchemaVersion, DomainSchemas)> {
    let text = entry.string()?;
    let version = SchemaVersion::new(text)
        .map_err(|error| entry.error(DefinitionErrorKind::MalformedSchemaVersion(error)))?;
    if text != SCHEMA_VERSION {
        return Err(entry.error(DefinitionErrorKind::UnsupportedSchemaVersion(
            text.to_owned(),
        )));
    }
    Ok((version, CURRENT_SCHEMAS))
}

/// A parsed Ritual root document.
#[derive(Debug, Clone, PartialEq)]
pub struct RitualDocument {
    /// The authored `giwri_schema`, exactly as declared.
    pub schema_version: SchemaVersion,
    /// The per-domain versions [`Self::schema_version`] selects. Held beside
    /// the authored constant rather than looked up again, so that every
    /// consumer of a parsed document reads the same resolution the parse
    /// accepted.
    pub schemas: DomainSchemas,
    pub ritual: Ritual,
    /// Absent when the Ritual is unfaulted.
    pub fault_overlay: Option<FaultOverlay>,
    /// Descriptive only, never execution-affecting, and therefore preserved
    /// as an opaque table rather than constrained by this surface.
    pub metadata: Option<toml::Table>,
}

impl RitualDocument {
    /// Parses a Ritual root document.
    ///
    /// This is parse plus local validation: names, paths, closed
    /// vocabularies, and per-construct shape. Cross-construct graph validation
    /// — reachability, cycles, derived edges, and binding overlap — is graph
    /// elaboration and is deliberately not performed here.
    ///
    /// # Errors
    ///
    /// Returns [`DefinitionError`] locating the first authored key that is not
    /// well-formed TOML, is unknown, is missing, has the wrong type, or
    /// violates a local rule of the authored surface.
    pub fn parse(text: &str) -> std::result::Result<Self, DefinitionError> {
        let document = parse_document("ritual document", text)?;
        let mut reader = TableReader::new("", &document);
        let (schema_version, schemas) = read_schema_version(&reader.required("giwri_schema")?)?;

        let ritual = Ritual::parse(&reader.required("ritual")?)?;
        let fault_overlay = match reader.optional("fault_overlay") {
            Some(entry) => Some(FaultOverlay::parse(&entry, &ritual)?),
            None => None,
        };
        let metadata = match reader.optional("metadata") {
            Some(entry) => Some(entry.raw_table()?),
            None => None,
        };
        reader.finish()?;

        Ok(Self {
            schema_version,
            schemas,
            ritual,
            fault_overlay,
            metadata,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::name::{Name, SlotRef};
    use crate::ritual::{
        AccessMode, BindingKind, Disposition, GatherSlot, InputSource, ReusePolicy, SlotKind,
    };
    use crate::scope::PathScope;

    /// The worked example of `docs/authored-surface-schema.md`, verbatim.
    pub(crate) const WORKED_EXAMPLE: &str = r#"giwri_schema = "0.0.1"

[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]

[ritual.summon.fetch-sources]
command = ["scripts/fetch-sources.sh"]
runtime = { capabilities = ["network"], timeout = "5m" }
binding = [
  { kind = "read",   path = "/config/sources.lock" },
  { kind = "effect", path = "/external/sources-registry" },
  { kind = "output", path = "/workspace/" },
]
input = [
  { from = "project.capture", target = "/config/", access = "read" },
]
slots.sources = { path = "/workspace/", kind = "tree" }

[ritual.summon.build]
command = ["make", "build"]
reuse   = "exact"
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "edit",    path = "/workspace/generated/" },
  { kind = "output",  path = "/dist/" },
  { kind = "scratch", path = "/scratch/" },
]
slots.artifacts = { path = "/dist/", kind = "tree" }

[ritual.summon.unit-tests]
command = ["make", "test"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "output", path = "/results/report.json" },
  { kind = "output", path = "/test-workspace/" },
]
slots.test-report = { path = "/results/report.json", kind = "file" }
slots.workspace   = { path = "/test-workspace/", kind = "tree" }
policy.resolved         = ["report", "audit-log"]
policy.contract_failed  = ["diagnose", "audit-log"]
policy.execution_failed = ["audit-log"]
policy.abandoned        = ["audit-log"]
policy.skipped          = ["audit-log"]

[ritual.summon.lint]
command = ["make", "lint"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "output", path = "/results/lint.json" },
]
slots.lint-report = { path = "/results/lint.json", kind = "file" }

[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
input = [
  { evidence-from = "unit-tests.workspace", target = "/evidence/workspace/", access = "read" },
]
binding = [
  { kind = "output", path = "/diagnosis.json" },
]
slots.diagnosis = { path = "/diagnosis.json", kind = "file" }

[ritual.summon.audit-log]
command = ["scripts/append-audit.sh"]
binding = [
  { kind = "effect", path = "/var/log/giwri/audit.ndjson" },
]

[ritual.summon.list-scenarios]
command = ["scripts/list-scenarios.sh"]
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "output", path = "/manifest.json" },
]
slots.scenarios = { path = "/manifest.json", kind = "collection" }

[ritual.summon.run-scenario]
command = ["scripts/run-scenario.sh", "/scenario.json"]
binding = [
  { kind = "output", path = "/result.json" },
]
slots.result = { path = "/result.json", kind = "file" }

[ritual.expansion.scenario-runs]
template   = "run-scenario"
collection = "list-scenarios.scenarios"
key        = "scenario_id"
item       = { target = "/scenario.json", access = "read" }

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"
slots.population = { kind = "collection" }

[ritual.summon.report]
command = ["scripts/report.sh"]
input = [
  { from = "unit-tests.test-report",      target = "/inputs/tests.json", access = "read" },
  { from = "lint.lint-report",            target = "/inputs/lint.json",  access = "read" },
  { from = "scenario-results.population", target = "/inputs/scenarios/", access = "read" },
]
binding = [
  { kind = "output", path = "/report.html" },
]
slots.report = { path = "/report.html", kind = "file" }

[fault_overlay]
root_seed  = "b7f2a6e1c9d84f3aa210e5c7b8914d02"
derivation = "giwri-fault-prng-v1"

[[fault_overlay.rule]]
target      = "unit-tests"
family      = "process-kill"
probability = 0.05

[metadata]
study     = "ci-pipeline-reliability"
condition = "baseline"
tags      = ["ci", "demo"]
"#;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    fn minimal(extra: &str) -> String {
        format!(
            concat!(
                "giwri_schema = \"0.0.1\"\n",
                "[ritual]\n",
                "name = \"minimal\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "{}\n"
            ),
            extra
        )
    }

    /// A minimal document carrying one extra root-level key.
    fn with_root_key(entry: &str) -> String {
        format!(
            concat!(
                "giwri_schema = \"0.0.1\"\n",
                "{}\n",
                "[ritual]\n",
                "name = \"minimal\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ),
            entry
        )
    }

    #[test]
    fn the_worked_example_parses_into_three_separate_domains() {
        let document = RitualDocument::parse(WORKED_EXAMPLE).unwrap();
        assert_eq!(document.schema_version.to_string(), SCHEMA_VERSION);

        let ritual = &document.ritual;
        assert_eq!(ritual.name, name("ci-pipeline"));
        assert_eq!(ritual.entries, vec![name("fetch-sources")]);
        assert_eq!(ritual.summons.len(), 9);
        assert_eq!(ritual.expansions.len(), 1);
        assert_eq!(ritual.gathers.len(), 1);
        assert!(ritual.declares_producer(&name("run-scenario")));
        assert!(ritual.declares_producer(&name("scenario-runs")));
        assert!(ritual.declares_producer(&name("scenario-results")));
        assert!(!ritual.declares_producer(&name("project")));

        let fetch = &ritual.summons[&name("fetch-sources")];
        assert_eq!(fetch.command, vec!["scripts/fetch-sources.sh".to_owned()]);
        assert_eq!(fetch.reuse, None, "an omitted reuse is not a declared one");
        let runtime = fetch.runtime.as_ref().expect("runtime is declared");
        assert_eq!(runtime.capabilities, vec!["network".to_owned()]);
        assert_eq!(runtime.timeout.as_deref(), Some("5m"));
        assert_eq!(
            fetch
                .bindings
                .iter()
                .map(|binding| binding.kind)
                .collect::<Vec<_>>(),
            vec![BindingKind::Read, BindingKind::Effect, BindingKind::Output]
        );
        assert_eq!(fetch.bindings[0].path.scope(), PathScope::File);
        assert_eq!(
            fetch.bindings[2].path.scope(),
            PathScope::RecursiveDirectory
        );
        assert_eq!(
            fetch.inputs[0].source,
            InputSource::Resolution(SlotRef::parse("project.capture").unwrap()),
            "the reserved project producer is referenceable but not declarable"
        );
        assert_eq!(fetch.inputs[0].target.as_str(), "/config/");
        assert_eq!(fetch.inputs[0].access, AccessMode::Read);
        assert_eq!(fetch.slots[&name("sources")].kind, SlotKind::Tree);
        assert_eq!(fetch.slots[&name("sources")].path.as_str(), "/workspace/");
        assert!(
            fetch.policy.is_none(),
            "omitted policy is not an empty policy"
        );
        assert!(fetch.after.is_empty());

        assert_eq!(
            ritual.summons[&name("build")].reuse,
            Some(ReusePolicy::Exact)
        );

        let unit_tests = &ritual.summons[&name("unit-tests")];
        let policy = unit_tests.policy.as_ref().expect("policy is declared");
        assert_eq!(
            policy.successors[&Disposition::Resolved],
            vec![name("report"), name("audit-log")]
        );
        assert_eq!(
            policy.successors[&Disposition::ContractFailed],
            vec![name("diagnose"), name("audit-log")]
        );
        assert_eq!(
            policy.successors.keys().copied().collect::<Vec<_>>(),
            vec![
                Disposition::Resolved,
                Disposition::ExecutionFailed,
                Disposition::ContractFailed,
                Disposition::Abandoned,
                Disposition::Skipped,
            ]
        );
        assert_eq!(unit_tests.slots[&name("test-report")].kind, SlotKind::File);

        let diagnose = &ritual.summons[&name("diagnose")];
        assert!(diagnose.inputs[0].source.is_evidence());
        assert_eq!(
            diagnose.inputs[0].source.slot_ref().to_string(),
            "unit-tests.workspace"
        );
        assert!(!unit_tests.inputs[0].source.is_evidence());

        assert!(ritual.summons[&name("audit-log")].slots.is_empty());
        assert_eq!(
            ritual.summons[&name("list-scenarios")].slots[&name("scenarios")].kind,
            SlotKind::Collection
        );
    }

    #[test]
    fn the_worked_example_maps_expansions_gathers_and_the_other_domains() {
        let document = RitualDocument::parse(WORKED_EXAMPLE).unwrap();
        let ritual = &document.ritual;

        let expansion = &ritual.expansions[&name("scenario-runs")];
        assert_eq!(expansion.template, name("run-scenario"));
        assert_eq!(expansion.collection.to_string(), "list-scenarios.scenarios");
        assert_eq!(expansion.key, name("scenario_id"));
        assert_eq!(expansion.item.target.as_str(), "/scenario.json");
        assert_eq!(expansion.item.access, AccessMode::Read);

        let gather = &ritual.gathers[&name("scenario-results")];
        assert_eq!(gather.expansion, name("scenario-runs"));
        assert_eq!(gather.member_slot, name("result"));
        assert_eq!(
            gather.slots[&name("population")],
            GatherSlot {
                kind: SlotKind::Collection
            }
        );

        let overlay = document
            .fault_overlay
            .as_ref()
            .expect("overlay is declared");
        assert_eq!(
            document.schemas.fault_overlay.to_string(),
            "0.0.1",
            "the overlay surface versions separately, under the mapped row"
        );
        assert_eq!(overlay.root_seed, "b7f2a6e1c9d84f3aa210e5c7b8914d02");
        assert_eq!(overlay.derivation, "giwri-fault-prng-v1");
        assert_eq!(overlay.rules.len(), 1);
        assert_eq!(overlay.rules[0].target, name("unit-tests"));
        assert_eq!(overlay.rules[0].family, "process-kill");
        assert!((overlay.rules[0].probability - 0.05).abs() < f64::EPSILON);

        let metadata = document.metadata.as_ref().expect("metadata is declared");
        assert_eq!(
            metadata["study"].as_str(),
            Some("ci-pipeline-reliability"),
            "descriptive metadata is preserved, not interpreted"
        );
        assert_eq!(metadata.len(), 3);
    }

    #[test]
    fn parsed_documents_are_plain_comparable_values() {
        let document = RitualDocument::parse(WORKED_EXAMPLE).unwrap();
        let copy = document.clone();
        assert_eq!(document, copy);
        assert_eq!(
            RitualDocument::parse(WORKED_EXAMPLE).unwrap(),
            document,
            "parsing is deterministic"
        );

        let mut reordered = document.clone();
        reordered.ritual.entries.push(name("build"));
        assert_ne!(reordered, document);

        let rendered = format!("{document:?}");
        assert!(rendered.contains("ci-pipeline"));
    }

    #[test]
    fn authoring_style_does_not_change_the_parsed_structure() {
        let keyed = minimal("slots.report = { path = \"/report.json\", kind = \"file\" }");
        let expanded = minimal(concat!(
            "[ritual.summon.only.slots.report]\n",
            "path = \"/report.json\"\n",
            "kind = \"file\"\n"
        ));
        assert_eq!(
            RitualDocument::parse(&keyed).unwrap(),
            RitualDocument::parse(&expanded).unwrap()
        );
    }

    #[test]
    fn optional_domains_are_absent_rather_than_defaulted() {
        let document = RitualDocument::parse(&minimal("")).unwrap();
        assert_eq!(document.fault_overlay, None);
        assert_eq!(document.metadata, None);
    }

    #[test]
    fn document_syntax_errors_are_reported_as_toml_errors() {
        let error = RitualDocument::parse("giwri_schema = ").err().unwrap();
        assert_eq!(error.location(), "ritual document");
        assert!(error.to_string().contains("invalid TOML"));
    }

    #[test]
    fn duplicate_constructs_are_rejected_by_the_keyed_table_form() {
        let text = format!(
            "{}[ritual.summon.only]\ncommand = [\"true\"]\n",
            minimal("")
        );
        let error = RitualDocument::parse(&text).err().unwrap();
        assert!(error.to_string().contains("invalid TOML: duplicate key"),);
    }

    /// The mapping table is pinned in full. A row's domain versions are what
    /// already-computed normalized identities were taken under, so a row may
    /// never change silently: this test is the record of what each accepted
    /// authored constant selects, and editing it is the deliberate act.
    #[test]
    fn the_schema_table_pins_what_each_authored_version_selects() {
        assert_eq!(
            SCHEMA_TABLE,
            &[(
                "0.0.1",
                DomainSchemas {
                    ritual: SchemaVersion {
                        major: 0,
                        minor: 0,
                        patch: 1
                    },
                    fault_overlay: SchemaVersion {
                        major: 0,
                        minor: 0,
                        patch: 1
                    },
                    project: SchemaVersion {
                        major: 0,
                        minor: 0,
                        patch: 1
                    },
                }
            )]
        );
        assert_eq!(
            SCHEMA_TABLE.last().unwrap().0,
            SCHEMA_VERSION,
            "the accepted constant is the table's newest row"
        );

        let row = SCHEMA_TABLE[0].1;
        let copied = row;
        assert_eq!(copied, row);
        assert!(format!("{row:?}").contains("fault_overlay"));
        assert_eq!(
            CURRENT_SCHEMAS,
            SCHEMA_TABLE.last().unwrap().1,
            "the accepted version resolves to the newest row, with no runtime search"
        );
    }

    /// Acceptance is `text == SCHEMA_VERSION`, not "`text` appears somewhere in
    /// `SCHEMA_TABLE`".
    ///
    /// The distinction is invisible while the table holds one row and is the
    /// whole point once it holds two: a historical row is kept so that already
    /// computed identities can be read back under the domain versions they
    /// were taken under, and keeping it must never make this build accept a
    /// document authored against that older surface. This test states the rule
    /// so that a second row cannot quietly change it — a lookup-based
    /// acceptance would have to delete history to keep the same behaviour.
    #[test]
    fn the_accepted_version_is_the_one_constant_rather_than_any_row_of_the_table() {
        let authored = |version: &str| {
            format!(
                concat!(
                    "giwri_schema = \"{}\"\n",
                    "[ritual]\n",
                    "name = \"minimal\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                version
            )
        };

        assert_eq!(
            RitualDocument::parse(&authored(SCHEMA_VERSION))
                .unwrap()
                .schemas,
            CURRENT_SCHEMAS,
            "the one accepted constant selects the newest row's domain versions"
        );

        // A well-formed version that is not the accepted constant is rejected
        // whether or not the table has ever carried it.
        for version in ["0.0.0", "0.0.2", "1.0.0"] {
            assert_eq!(
                (
                    version,
                    RitualDocument::parse(&authored(version))
                        .err()
                        .unwrap()
                        .kind()
                ),
                (
                    version,
                    &DefinitionErrorKind::UnsupportedSchemaVersion(version.to_owned())
                ),
                "acceptance is equality with the newest version, not table membership"
            );
        }
    }

    #[test]
    fn the_schema_version_is_required_typed_and_pinned() {
        let missing = RitualDocument::parse("[ritual]\n").err().unwrap();
        assert_eq!(missing.location(), "giwri_schema");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        let mistyped = RitualDocument::parse("giwri_schema = 1\n").err().unwrap();
        assert_eq!(
            mistyped.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );

        let unsupported = RitualDocument::parse("giwri_schema = \"0.0.2\"\n")
            .err()
            .unwrap();
        assert_eq!(
            unsupported.kind(),
            &DefinitionErrorKind::UnsupportedSchemaVersion("0.0.2".to_owned())
        );
        assert_eq!(unsupported.location(), "giwri_schema");

        let malformed = RitualDocument::parse("giwri_schema = \"one\"\n")
            .err()
            .unwrap();
        assert_eq!(
            malformed.kind(),
            &DefinitionErrorKind::MalformedSchemaVersion(SchemaVersionError::ComponentCount)
        );
        assert_eq!(malformed.location(), "giwri_schema");
    }

    /// The accepted spelling is exactly three decimal components: one version
    /// has one spelling, so a build and an author cannot disagree about which
    /// surface a document was written against.
    #[test]
    fn a_schema_version_is_three_decimal_components_and_nothing_else() {
        let parsed = SchemaVersion::new("1.20.300").unwrap();
        assert_eq!(
            parsed,
            SchemaVersion {
                major: 1,
                minor: 20,
                patch: 300
            }
        );
        assert_eq!(parsed.to_string(), "1.20.300", "Display round-trips");
        assert_eq!(SchemaVersion::new("0.0.0").unwrap().to_string(), "0.0.0");

        let copied = parsed;
        assert_eq!(copied, parsed);
        assert!(format!("{parsed:?}").contains("300"));

        for (text, expected) in [
            ("0.0", SchemaVersionError::ComponentCount),
            ("0.0.1.2", SchemaVersionError::ComponentCount),
            ("0..1", SchemaVersionError::EmptyComponent),
            ("", SchemaVersionError::ComponentCount),
            ("0.0.", SchemaVersionError::EmptyComponent),
            ("0.0.+1", SchemaVersionError::NonDecimalComponent),
            ("0.0.-1", SchemaVersionError::NonDecimalComponent),
            ("0.0. 1", SchemaVersionError::NonDecimalComponent),
            ("0.0.1-rc.1", SchemaVersionError::ComponentCount),
            ("0.0.1+build", SchemaVersionError::NonDecimalComponent),
            ("0.0.01", SchemaVersionError::LeadingZero),
            ("00.0.1", SchemaVersionError::LeadingZero),
            (
                "0.0.99999999999999999999",
                SchemaVersionError::ComponentOutOfRange,
            ),
        ] {
            assert_eq!(
                (text, SchemaVersion::new(text).err().unwrap()),
                (text, expected)
            );
        }
    }

    #[test]
    fn every_schema_version_rejection_has_a_stable_message() {
        for (error, message) in [
            (
                SchemaVersionError::ComponentCount,
                "schema version must be written as '<major>.<minor>.<patch>'",
            ),
            (
                SchemaVersionError::EmptyComponent,
                "schema version component must not be empty",
            ),
            (
                SchemaVersionError::NonDecimalComponent,
                "schema version component must be decimal digits only",
            ),
            (
                SchemaVersionError::LeadingZero,
                "schema version component must not carry a leading zero",
            ),
            (
                SchemaVersionError::ComponentOutOfRange,
                "schema version component does not fit a 64-bit number",
            ),
        ] {
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn the_ritual_domain_is_required_and_the_others_must_be_tables() {
        let missing = RitualDocument::parse("giwri_schema = \"0.0.1\"\n")
            .err()
            .unwrap();
        assert_eq!(missing.location(), "ritual");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        let overlay = RitualDocument::parse(&with_root_key("fault_overlay = 1"))
            .err()
            .unwrap();
        assert_eq!(overlay.location(), "fault_overlay");
        assert_eq!(
            overlay.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        let metadata = RitualDocument::parse(&with_root_key("metadata = 1"))
            .err()
            .unwrap();
        assert_eq!(metadata.location(), "metadata");
        assert_eq!(
            metadata.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );
    }

    #[test]
    fn unknown_top_level_keys_are_rejected() {
        let error = RitualDocument::parse(&with_root_key("extras = 1"))
            .err()
            .unwrap();
        assert_eq!(error.location(), "extras");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnknownKey("extras".to_owned())
        );
    }
}
