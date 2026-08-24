//! The Ritual root document: three independently normalized domains under one
//! schema version.
//!
//! The domains are separate types because the table boundary *is* the domain
//! boundary. No key straddles them, descriptive metadata cannot reach the
//! functional definition, and the fault overlay carries its own lineage.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::fault_overlay::FaultOverlay;
use crate::reader::{Result, TableReader, parse_document};
use crate::ritual::Ritual;

/// The only authored schema version this build accepts.
pub const SCHEMA_VERSION: i64 = 1;

/// Reads and validates the `schema_version` key of an authored document.
pub(crate) fn read_schema_version(reader: &mut TableReader<'_>) -> Result<i64> {
    let entry = reader.required("schema_version")?;
    let version = entry.integer()?;
    if version != SCHEMA_VERSION {
        return Err(entry.error(DefinitionErrorKind::UnsupportedSchemaVersion(version)));
    }
    Ok(version)
}

/// A parsed Ritual root document.
#[derive(Debug, Clone, PartialEq)]
pub struct RitualDocument {
    pub schema_version: i64,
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
        let schema_version = read_schema_version(&mut reader)?;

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
    pub(crate) const WORKED_EXAMPLE: &str = r#"schema_version = 1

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
                "schema_version = 1\n",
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
                "schema_version = 1\n",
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
        assert_eq!(document.schema_version, SCHEMA_VERSION);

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
        let error = RitualDocument::parse("schema_version = ").err().unwrap();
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

    #[test]
    fn the_schema_version_is_required_typed_and_pinned() {
        let missing = RitualDocument::parse("[ritual]\n").err().unwrap();
        assert_eq!(missing.location(), "schema_version");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        let mistyped = RitualDocument::parse("schema_version = \"1\"\n")
            .err()
            .unwrap();
        assert_eq!(
            mistyped.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "an integer",
                found: "string",
            }
        );

        let unsupported = RitualDocument::parse("schema_version = 2\n").err().unwrap();
        assert_eq!(
            unsupported.kind(),
            &DefinitionErrorKind::UnsupportedSchemaVersion(2)
        );
        assert_eq!(unsupported.location(), "schema_version");
    }

    #[test]
    fn the_ritual_domain_is_required_and_the_others_must_be_tables() {
        let missing = RitualDocument::parse("schema_version = 1\n").err().unwrap();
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
