//! Reads, parses, and validates one Ritual root document from disk.
//!
//! Every `giwri` subcommand needs the same pipeline first: read the file,
//! parse it, graph-validate it, and derive its content identities and a
//! deterministic static plan. This module is that pipeline, so each command
//! only adds what it reports on top of an already-[`Loaded`] document.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use giwri_grammar::{ConsumerRitualDocument, ProjectConfig};
use giwri_ritual::{
    ConsumerDocumentIdentity, DocumentIdentity, StaticPlan, ValidatedConsumerRitual,
    ValidatedRitual,
};
use std::fs;
use std::path::{Path, PathBuf};

/// A Ritual root document read from disk, parsed, graph-validated, and
/// resolved into the derived facts every command reports on.
#[derive(Debug)]
pub struct Loaded {
    pub graph: ValidatedRitual,
    pub identity: DocumentIdentity,
    pub plan: StaticPlan,
    /// The exact source text read for this invocation, retained so execution
    /// provenance can preserve it only after project admission succeeds.
    pub source_text: String,
}

/// Reads `path`, parses it, and validates its graph.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the first failure: the file could not be
/// read, the document does not parse, one of its domains has no canonical
/// identity, or its graph does not validate.
pub fn load(path: &Path) -> Result<Loaded, GiwriError> {
    load_text(read(path)?)
}

/// Parses and validates a Ritual document from already-pinned source text.
///
/// This is the disk-independent half of [`load`], used when an execution
/// resumes from the exact `DefinitionText` preserved in its `GraphInstance`.
/// It deliberately does not resolve a source path or consult mutable files.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the first parse, normalization, or graph
/// validation failure in the pinned document.
pub(crate) fn load_text(text: String) -> Result<Loaded, GiwriError> {
    let (identity, document) = DocumentIdentity::compute(&text)?;
    let graph = ValidatedRitual::validate(document.ritual)?;
    let plan = StaticPlan::compute(&graph);
    Ok(Loaded {
        graph,
        identity,
        plan,
        source_text: text,
    })
}

/// A document `giwri validate` accepted, on either authored surface.
#[derive(Debug)]
pub enum Validated {
    Executable(Box<Loaded>),
    /// Checked completely, and refused by everything that would run it.
    ConsumerDeclared(Box<ConsumerDeclared>),
}

/// A consumer-declared Ritual and the identities its document has.
#[derive(Debug)]
pub struct ConsumerDeclared {
    pub ritual: ValidatedConsumerRitual,
    pub identity: ConsumerDocumentIdentity,
}

/// Reads and validates `path` on whichever surface it declares.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the first failure.
pub fn load_for_validation(path: &Path) -> Result<Validated, GiwriError> {
    let text = read(path)?;
    if !ConsumerRitualDocument::is_declared_by(&text) {
        return Ok(Validated::Executable(Box::new(load_text(text)?)));
    }
    let (identity, document) = ConsumerDocumentIdentity::compute(&text)?;
    let ritual = ValidatedConsumerRitual::validate(document.ritual)?;
    Ok(Validated::ConsumerDeclared(Box::new(ConsumerDeclared {
        ritual,
        identity,
    })))
}

/// The exact source text of `path`, before any surface is chosen.
///
/// # Errors
///
/// As [`load`], for an unreadable file.
pub(crate) fn read_source(path: &Path) -> Result<String, GiwriError> {
    read(path)
}

fn read(path: &Path) -> Result<String, GiwriError> {
    Ok(fs::read_to_string(path).map_err(|source| {
        CliError::new(
            path.display().to_string(),
            CliErrorKind::UnreadableFile(source.to_string()),
        )
    })?)
}

/// Reads and parses `path` as a `giwri.toml` project configuration.
///
/// V1 static analysis of a Ritual document does not depend on the project
/// configuration, so this is validation only: a `--project` flag adds this
/// check without changing any other command's report.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the failure: the file could not be read,
/// or the document does not parse.
pub fn load_project(path: &Path) -> Result<ProjectConfig, GiwriError> {
    Ok(ProjectConfig::parse(&read(path)?)?)
}

/// The Ritual document path named either positionally or with `--file`,
/// exactly one of the two.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct FileArgs {
    /// The Ritual root document to read.
    path: Option<PathBuf>,

    /// The Ritual root document to read, given as a flag instead of
    /// positionally.
    #[arg(long = "file")]
    file: Option<PathBuf>,
}

impl FileArgs {
    /// The positional argument, when it is a typed record identity or a
    /// `DefinitionText` digest rather than a path: `graph` overlays a
    /// recorded `GraphInstance` named this way, or renders the stored
    /// definition text. `--file` always names a document.
    #[must_use]
    pub fn record_id(&self) -> Option<&str> {
        self.path
            .as_deref()
            .and_then(std::path::Path::to_str)
            .filter(|value| {
                self.file.is_none()
                    && (value.parse::<giwri_domain::RecordId>().is_ok()
                        || value
                            .parse::<giwri_domain::ContentDigest>()
                            .is_ok_and(|digest| {
                                digest.domain() == giwri_domain::DigestDomain::DefinitionText
                            }))
            })
    }

    /// Resolves the one Ritual document path this invocation named.
    ///
    /// # Errors
    ///
    /// Returns [`CliError`] when neither or both of the positional and
    /// `--file` forms were given. Naming neither or both is a *usage* error
    /// rather than a command-execution error — nothing has been read yet —
    /// so this is deliberately the CLI's own error type and never a
    /// [`GiwriError`]: the caller reports it the way it reports a clap usage
    /// error, on stderr with exit 2 whether or not `--json` was requested.
    pub fn resolve(&self) -> Result<PathBuf, CliError> {
        match (&self.path, &self.file) {
            (Some(_), Some(_)) => Err(CliError::new(
                "file",
                CliErrorKind::ConflictingFileArguments,
            )),
            (Some(path), None) | (None, Some(path)) => Ok(path.clone()),
            (None, None) => Err(CliError::new("file", CliErrorKind::MissingFileArgument)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_error::GiwriError;
    use std::io::Write as _;

    fn write_fixture(text: &str) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        file
    }

    const MINIMAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\n",
        "entries = [\"only\"]\n",
        "[ritual.summon.only]\n",
        "command = [\"true\"]\n",
    );

    #[test]
    fn a_valid_document_loads_every_derived_fact() {
        let file = write_fixture(MINIMAL);
        let loaded = load(file.path()).unwrap();
        assert_eq!(loaded.graph.summons().len(), 1);
        assert_eq!(loaded.plan.order().len(), 1);
        assert!(loaded.identity.normalized_fault_overlay().is_none());
    }

    #[test]
    fn pinned_source_text_loads_without_consulting_a_path() {
        let loaded = load_text(MINIMAL.to_owned()).unwrap();
        assert_eq!(loaded.graph.summons().len(), 1);
        assert_eq!(loaded.plan.order().len(), 1);
        assert_eq!(loaded.source_text, MINIMAL);
    }

    /// Names which layer produced `error`, for a plain string comparison.
    /// `matches!` would work too, but its untaken arm is an untaken branch no
    /// single always-matching fixture can cover; a discriminant string
    /// carries the same fact without an uncoverable branch, and every arm
    /// below is exercised across this module's fixtures.
    fn layer(error: &GiwriError) -> &'static str {
        match error {
            GiwriError::Definition(_) => "definition",
            GiwriError::Graph(_) => "graph",
            GiwriError::Admission(_) => "admission",
            GiwriError::Normalization(_) => "normalization",
            GiwriError::Cli(_) => "cli",
            GiwriError::Lore(_) => "lore",
            GiwriError::Exec(_) => "exec",
        }
    }

    #[test]
    fn a_lore_rejection_is_its_own_layer() {
        let error = GiwriError::Lore(giwri_lore::LoreError::new(
            "x",
            giwri_lore::LoreErrorKind::StoreNotInitialized,
        ));
        assert_eq!(layer(&error), "lore");
    }

    #[test]
    fn an_exec_rejection_is_its_own_layer() {
        let error = GiwriError::Exec(crate::exec_error::ExecError::new(
            "--entry",
            crate::exec_error::ExecErrorKind::UndeclaredEntry("build".to_owned()),
        ));
        assert_eq!(layer(&error), "exec");
    }

    const CONSUMER: &str = concat!(
        "giwri_schema = \"0.6.0\"\n",
        "[ritual]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
        "[ritual.runtime.local]\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n",
    );

    #[test]
    fn validation_accepts_both_surfaces_and_execution_only_one() {
        let consumer = write_fixture(CONSUMER);
        let validated = load_for_validation(consumer.path()).unwrap();
        assert!(format!("{validated:?}").starts_with("ConsumerDeclared"));
        let refused = load(consumer.path()).unwrap_err();
        assert_eq!(
            (layer(&refused), refused.location()),
            ("definition", "giwri_schema")
        );
        assert!(refused.to_string().contains("cannot yet be inspected"));

        let executable = write_fixture(MINIMAL);
        let validated = load_for_validation(executable.path()).unwrap();
        assert!(format!("{validated:?}").starts_with("Executable"));
    }

    #[test]
    fn a_consumer_declared_refusal_names_its_layer() {
        let text = CONSUMER.replace("entries = [\"only\"]", "entries = [\"other\"]");
        let error = load_for_validation(write_fixture(&text).path()).unwrap_err();
        assert_eq!(
            (layer(&error), error.location()),
            ("admission", "ritual.entries")
        );
        assert!(error.to_string().contains("'other'"));
        for (text, expected) in [
            ("giwri_schema = \"0.6.0\"\n", "definition"),
            ("giwri_schema = ", "definition"),
        ] {
            let error = load_for_validation(write_fixture(text).path()).unwrap_err();
            assert_eq!(layer(&error), expected);
        }
        let missing = load_for_validation(Path::new("/nonexistent/ritual.toml")).unwrap_err();
        assert_eq!(layer(&missing), "cli");
    }

    #[test]
    fn a_missing_file_is_a_located_cli_error() {
        let error = load(Path::new("/nonexistent/giwri-cli-fixture.toml")).unwrap_err();
        assert_eq!(layer(&error), "cli");
        assert_eq!(error.location(), "/nonexistent/giwri-cli-fixture.toml");
    }

    #[test]
    fn a_syntax_error_surfaces_as_a_definition_error() {
        let file = write_fixture("giwri_schema = ");
        let error = load(file.path()).unwrap_err();
        assert_eq!(layer(&error), "definition");
    }

    #[test]
    fn an_unrepresentable_domain_surfaces_as_a_normalization_error() {
        let file = write_fixture(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n",
        ));
        let error = load(file.path()).unwrap_err();
        assert_eq!(layer(&error), "normalization");
        assert_eq!(error.location(), "metadata.started_at");
    }

    #[test]
    fn a_graph_error_surfaces_as_a_graph_error() {
        let file = write_fixture(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\", \"b\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\n",
            "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n"
        ));
        let error = load(file.path()).unwrap_err();
        assert_eq!(layer(&error), "graph");
    }

    #[test]
    fn an_unsatisfiable_routing_error_surfaces_through_the_cli_loader() {
        let file = write_fixture(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\n",
            "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
            "policy.contract_failed = [\"b\"]\n",
            "[ritual.summon.b]\ncommand = [\"true\"]\n",
            "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n"
        ));
        let error = load(file.path()).unwrap_err();
        assert_eq!(layer(&error), "graph");
        assert_eq!(error.location(), "ritual.summon.b.input[0].from");
        assert!(error.to_string().contains("contract_failed"));
    }

    #[test]
    fn an_orphaned_fault_rule_target_surfaces_as_a_located_definition_error() {
        let file = write_fixture(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[fault_overlay]\n",
            "root_seed = \"b7f2\"\nderivation = \"giwri-fault-prng-v1\"\n",
            "[[fault_overlay.rule]]\n",
            "target = \"no-such-summon\"\nfamily = \"process-kill\"\nprobability = 0.05\n",
        ));
        let error = load(file.path()).unwrap_err();
        assert_eq!(layer(&error), "definition");
        assert_eq!(error.location(), "fault_overlay.rule[0].target");
        assert!(
            error
                .to_string()
                .contains("'no-such-summon' is not a declared Summon")
        );
    }

    #[test]
    fn a_project_configuration_loads_and_rejects_the_same_way_as_a_ritual() {
        let file = write_fixture(
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"anywhere\", \"below\", \"examples\", \"ritual.toml\"]\n",
        );
        let config = load_project(file.path()).unwrap();
        assert_eq!(config.project.name, "p");

        let broken = write_fixture("giwri_schema = \"0.5.1\"\n");
        let error = load_project(broken.path()).unwrap_err();
        assert_eq!(layer(&error), "definition");

        let missing = load_project(Path::new("/nonexistent/giwri-cli-project.toml")).unwrap_err();
        assert_eq!(layer(&missing), "cli");
    }

    #[test]
    fn file_args_resolve_exactly_one_source() {
        let neither = FileArgs {
            path: None,
            file: None,
        };
        assert_eq!(
            neither.resolve().unwrap_err(),
            CliError::new("file", CliErrorKind::MissingFileArgument)
        );

        let both = FileArgs {
            path: Some(PathBuf::from("a")),
            file: Some(PathBuf::from("b")),
        };
        assert_eq!(
            both.resolve().unwrap_err(),
            CliError::new("file", CliErrorKind::ConflictingFileArguments)
        );

        let positional = FileArgs {
            path: Some(PathBuf::from("a")),
            file: None,
        };
        assert_eq!(positional.resolve().unwrap(), PathBuf::from("a"));

        let flagged = FileArgs {
            path: None,
            file: Some(PathBuf::from("b")),
        };
        assert_eq!(flagged.resolve().unwrap(), PathBuf::from("b"));
    }

    /// The shipped examples are operator-facing documentation, and a schema
    /// bump that regenerates every test fixture would otherwise rot them
    /// silently: nothing else in the workspace reads them. Every
    /// `examples/*/ritual.toml` must load — parse, carry canonical domain
    /// identities, and validate as a graph — at the current schema, which
    /// for an authored Ritual is the consumer-declared `0.6.0` surface: no
    /// shipped example may demonstrate the producer-routed one.
    #[test]
    fn every_shipped_example_loads_at_the_current_schema() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples");
        let mut loaded = 0;
        for entry in fs::read_dir(&examples).expect("the examples directory ships with the repo") {
            let ritual = entry
                .expect("a readable directory entry")
                .path()
                .join("ritual.toml");
            if !ritual.is_file() {
                continue;
            }
            let outcome = load_for_validation(&ritual);
            let description = format!(
                "{} must load at the current schema: {outcome:?}",
                ritual.display()
            );
            assert!(
                matches!(outcome, Ok(Validated::ConsumerDeclared(_))),
                "{description}"
            );
            // Each example ships as an initialized project, and its marker
            // must stay a configuration the current schema accepts.
            let configuration = ritual.with_file_name("giwri.toml");
            let text = fs::read_to_string(&configuration);
            let shipped = format!(
                "{} ships with its example: {text:?}",
                configuration.display()
            );
            assert!(text.is_ok(), "{shipped}");
            let parsed = giwri_grammar::ProjectConfig::parse(text.as_deref().expect(&shipped));
            let described = format!(
                "{} must parse at the current schema: {parsed:?}",
                configuration.display()
            );
            assert!(parsed.is_ok(), "{described}");
            // The examples sit inside this repository, and the repository
            // itself may one day be an initialized giwri project. Each
            // example must still resolve to ITSELF from anywhere within it —
            // its own marker shadows every enclosing root — or a run inside
            // an example would silently operate on the repository's project.
            let example = configuration.parent().expect("the example directory");
            assert_eq!(
                crate::project_resolution::nearest_root(example).as_deref(),
                Some(example),
                "the example is its own nearest initialized root"
            );
            assert_eq!(
                crate::project_resolution::nearest_root(&example.join("anywhere").join("below"))
                    .as_deref(),
                Some(example),
                "and it shadows every enclosing project from any depth within it"
            );
            loaded += 1;
        }
        assert!(
            loaded >= 6,
            "the shipped examples were found and loaded, not silently skipped: {loaded}"
        );
    }
}
