//! Reads, parses, composes and validates one Ritual root document.
//!
//! Every `giwri` subcommand needs the same pipeline first: read the file,
//! parse it, compose it with whatever fills its Alcoves, validate it, and
//! derive its content identities. This module is that pipeline, live from
//! the project's files or pinned from a run's recorded texts, so each
//! command only adds what it reports on top of an already-[`Loaded`]
//! document. [`giwri_ritual::Composition::compose`] is the one composer: a
//! plain Ritual and a fill on its own pass through it with no fills.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use giwri_domain::{ContentDigest, DigestDomain};
use giwri_engine::{PinnedComposition, PinnedFill};
use giwri_grammar::{Name, ProjectConfig};
use giwri_ritual::{
    Component, Composition, CompositionCode, CompositionError, CompositionMode, CompositionRefusal,
    DocumentIdentity, ValidatedConsumerRitual,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// A Ritual root document read from disk, parsed, composed, validated, and
/// resolved into the identities every command reports on.
#[derive(Debug)]
pub struct Loaded {
    /// The validated Ritual: the flattened graph of a composed definition.
    pub ritual: ValidatedConsumerRitual,
    /// The identities of the root document's own text.
    pub identity: DocumentIdentity,
    /// The exact source text read for this invocation, retained so execution
    /// provenance can preserve it only after project admission succeeds.
    pub source_text: String,
    /// The fills of a composed definition, and what a run of it pins; `None`
    /// for a plain Ritual or a fill run on its own.
    pub composed: Option<ComposedFills>,
}

/// The fill texts a composed definition was composed from, and the
/// composition a run of it pins.
#[derive(Debug)]
pub struct ComposedFills {
    /// Each fill's exact text, by Alcove.
    pub texts: BTreeMap<Name, String>,
    /// The fill texts' identities and the flattened-definition identity.
    pub pinned: PinnedComposition,
}

impl Loaded {
    /// Each fill's text by Alcove, for admission: empty unless composed.
    #[must_use]
    pub fn fill_texts(&self) -> BTreeMap<Name, &str> {
        self.composed
            .iter()
            .flat_map(|composed| &composed.texts)
            .map(|(alcove, text)| (alcove.clone(), text.as_str()))
            .collect()
    }

    /// What a run of this definition pins beside its root text.
    #[must_use]
    pub fn pinned_composition(&self) -> Option<PinnedComposition> {
        self.composed
            .as_ref()
            .map(|composed| composed.pinned.clone())
    }
}

/// The project a live load resolves a parent's fills against: its root
/// directory and its parsed `giwri.toml`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LiveProject<'a> {
    pub(crate) root: &'a Path,
    pub(crate) config: &'a ProjectConfig,
}

/// Reads `path`, parses it, and validates it, with no project: a parent's
/// Alcoves have no fill.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the first failure: the file could not be
/// read, the document does not parse, one of its domains has no canonical
/// identity, it does not compose, or the Ritual does not validate.
pub fn load(path: &Path) -> Result<Loaded, GiwriError> {
    load_live_text(read(path)?, path, None)
}

/// The live loader: reads `path` and composes it with the fills `project`
/// binds to it, each read from its own bound path.
///
/// # Errors
///
/// As [`load`], with a fill's refusal located in that fill's bound path and
/// a binding's in `giwri.toml`.
pub(crate) fn load_live(
    path: &Path,
    project: Option<LiveProject<'_>>,
) -> Result<Loaded, GiwriError> {
    let text = read(path)?;
    load_live_text(text, path, project)
}

/// [`load_live`] of `text`, already read from `path`.
///
/// # Errors
///
/// As [`load_live`].
pub(crate) fn load_live_text(
    text: String,
    path: &Path,
    project: Option<LiveProject<'_>>,
) -> Result<Loaded, GiwriError> {
    let Some((alias, fills)) = project.and_then(|project| bound_fills(project, path)) else {
        return composed(text, BTreeMap::new(), Origin::Authored, |_| None);
    };
    let mut texts = BTreeMap::new();
    let mut bound_paths = BTreeMap::new();
    for (alcove, (file, location)) in fills {
        texts.insert(alcove.clone(), read(&location)?);
        bound_paths.insert(alcove, file);
    }
    composed(text, texts, Origin::Authored, |refusal| {
        match refusal.component() {
            Component::Fill(alcove) => bound_paths.get(alcove).cloned(),
            _ => None,
        }
    })
    .map_err(|error| bound_refusal(error, &alias))
}

/// Each fill a binding names, by Alcove: the fill's bound path as written,
/// and where it is on disk.
type BoundFills = BTreeMap<Name, (String, PathBuf)>;

/// The alias bound to `path` and each fill its binding names. `None` when
/// nothing binds `path`, or its binding fills nothing.
fn bound_fills(project: LiveProject<'_>, path: &Path) -> Option<(String, BoundFills)> {
    let (alias, binding) =
        crate::history_association::binding_for_path(project.root, path, project.config)?;
    if binding.fill.is_empty() {
        return None;
    }
    let fills = binding
        .fill
        .iter()
        .map(|(alcove, fill_alias)| {
            let bound = project.config.rituals[fill_alias].path.as_str().to_owned();
            let location = project.root.join(&bound);
            (alcove.clone(), (bound, location))
        })
        .collect();
    Some((alias.to_owned(), fills))
}

/// A binding that fills too little or too much is the project's to fix:
/// relocate those refusals into `giwri.toml`.
fn bound_refusal(error: GiwriError, alias: &str) -> GiwriError {
    let GiwriError::Composition(composed) = &error else {
        return error;
    };
    match composed.refusal().error() {
        CompositionError::Composition {
            code: CompositionCode::MissingFill | CompositionCode::UnknownAlcove,
            ..
        } => GiwriError::composed(
            composed
                .refusal()
                .clone()
                .relocated(Component::Project, format!("ritual.{alias}.fill")),
            Some(giwri_grammar::vocabulary::documents::PROJECT_MANIFEST.to_owned()),
        ),
        _ => error,
    }
}

/// Where a Ritual's texts were read from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// The project's files, which their author can still correct.
    Authored,
    /// The store, as a run pinned them.
    Pinned,
}

/// Composes `text` with `fills`, naming the file of a refusal located in a
/// fill by `file_of`. An authored text is also held to
/// [`Composition::check_authoring`].
fn composed(
    text: String,
    fills: BTreeMap<Name, String>,
    origin: Origin,
    file_of: impl Fn(&CompositionRefusal) -> Option<String>,
) -> Result<Loaded, GiwriError> {
    let borrowed: BTreeMap<Name, &str> = fills
        .iter()
        .map(|(alcove, fill)| (alcove.clone(), fill.as_str()))
        .collect();
    let composition = Composition::compose(&text, &borrowed)
        .and_then(|composition| {
            if origin == Origin::Authored {
                composition.check_authoring()?;
            }
            Ok(composition)
        })
        .map_err(|refusal| {
            let file = file_of(&refusal);
            GiwriError::composed(refusal, file)
        })?;
    let composed = (composition.mode() == CompositionMode::Composed).then(|| {
        let pinned = fills
            .iter()
            .map(|(alcove, fill)| {
                PinnedFill::new(
                    alcove.clone(),
                    ContentDigest::compute(DigestDomain::DefinitionText, fill.as_bytes()),
                )
            })
            .collect();
        ComposedFills {
            pinned: PinnedComposition::new(composition.flattened_definition(), pinned)
                .expect("a composed definition has fills, ordered by Alcove"),
            texts: fills,
        }
    });
    let identity = *composition.root_identity();
    Ok(Loaded {
        ritual: composition.into_ritual(),
        identity,
        source_text: text,
        composed,
    })
}

/// Parses and validates a Ritual document from already-pinned source text,
/// with no fill: a plain Ritual, or a fill run on its own.
///
/// This is [`load`] without the disk, and without the rules only an author is
/// held to ([`Composition::check_authoring`]), used when an execution
/// resumes from the exact `DefinitionText` preserved in its `GraphInstance`.
/// It deliberately does not resolve a source path or consult mutable files.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the first parse, normalization, or
/// validation failure in the pinned document.
pub(crate) fn load_text(text: String) -> Result<Loaded, GiwriError> {
    composed(text, BTreeMap::new(), Origin::Pinned, |_| None)
}

/// The pinned loader: the root text and the fill texts a run pinned, read
/// from the store by digest and never from the project's files, composed,
/// and refused unless they reproduce the pinned flattened-definition
/// identity. `composition` is the run's pinned composition (schema 3), or
/// `None` for a plain or standalone run (schema 1 or 2).
///
/// # Errors
///
/// Returns the reason as text when a text is missing, damaged, or does not
/// reproduce the pin; a fill's composition refusal is located in
/// `fill <alcove> (pinned <digest>)`.
pub(crate) fn load_pinned(
    content: &giwri_store::ContentStore<giwri_store::LocalObjectStore>,
    root: ContentDigest,
    composition: Option<&PinnedComposition>,
) -> Result<Loaded, PinnedLoadError> {
    let text = |digest: &ContentDigest| -> Result<String, PinnedLoadError> {
        let bytes = content
            .load(digest)
            .map_err(|error| PinnedLoadError::Text(error.to_string()))?;
        String::from_utf8(bytes).map_err(|error| PinnedLoadError::Text(error.to_string()))
    };
    let root_text = text(&root)?;
    let Some(composition) = composition else {
        return load_text(root_text).map_err(PinnedLoadError::Refused);
    };
    let mut fills = BTreeMap::new();
    let mut labels = BTreeMap::new();
    for fill in composition.fills() {
        fills.insert(fill.alcove().clone(), text(&fill.definition_text())?);
        labels.insert(
            fill.alcove().clone(),
            format!("fill {} (pinned {})", fill.alcove(), fill.definition_text()),
        );
    }
    let loaded = composed(root_text, fills, Origin::Pinned, |refusal| {
        match refusal.component() {
            Component::Fill(alcove) => labels.get(alcove).cloned(),
            _ => None,
        }
    })
    .map_err(PinnedLoadError::Refused)?;
    if loaded.pinned_composition().as_ref() != Some(composition) {
        return Err(PinnedLoadError::Text(
            "the pinned fill texts do not compose to the run's flattened-definition identity"
                .to_owned(),
        ));
    }
    Ok(loaded)
}

/// Why a pinned definition did not load.
#[derive(Debug)]
pub(crate) enum PinnedLoadError {
    /// A text is missing, damaged, or does not reproduce its pin.
    Text(String),
    /// The pinned texts were refused, located in the component at fault.
    Refused(GiwriError),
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
        giwri_grammar::schema_line!(),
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
        assert_eq!(loaded.ritual.ritual().summons.len(), 1);
        assert!(loaded.identity.normalized_fault_overlay().is_none());
    }

    #[test]
    fn pinned_source_text_loads_without_consulting_a_path() {
        let loaded = load_text(MINIMAL.to_owned()).unwrap();
        assert_eq!(loaded.ritual.ritual().summons.len(), 1);
        assert_eq!(loaded.source_text, MINIMAL);
    }

    /// A slot no payload can satisfy is refused where its author can correct
    /// it. A run that pinned one before the rule still loads.
    #[test]
    fn a_file_slot_at_a_fresh_directory_is_refused_authored_and_loads_pinned() {
        let text = format!(
            "{MINIMAL}binding = [{{ kind = \"create\", path = \"/r.json\" }}]\nslots.r = {{ path = \"/r.json\", kind = \"json\" }}\n"
        );
        let error = load(write_fixture(&text).path()).unwrap_err();
        assert_eq!(
            (crate::error_code::code(&error), error.location()),
            ("slot_at_fresh_directory", "ritual.summon.only.slots.r")
        );
        assert_eq!(load_text(text.clone()).unwrap().source_text, text);
        let (_directory, content) = pinned_store();
        let root = preserved(&content, &text);
        assert_eq!(load_pinned(&content, root, None).unwrap().source_text, text);
    }

    /// A Gather's `slots` line says nothing, so an author is told to delete it
    /// and a run that pinned it still loads, as the same definition.
    #[test]
    fn a_gather_that_declares_slots_is_refused_authored_and_loads_pinned() {
        let plain = include_str!("../tests/fixtures/admission-mapped-expansion.toml");
        let gather = plain.find("[ritual.gather.").unwrap();
        let line = gather + plain[gather..].find("member-slot").unwrap();
        let mut text = plain.to_owned();
        text.insert_str(line, "slots.population = { kind = \"collection\" }\n");
        let error = load(write_fixture(&text).path()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "gather_slots_declared");
        assert_eq!(error.location(), "ritual.gather.findings.slots");
        let (_directory, content) = pinned_store();
        let root = preserved(&content, &text);
        let pinned = load_pinned(&content, root, None).unwrap();
        assert_eq!(pinned.source_text, text);
        assert_eq!(
            pinned.identity.normalized_definition(),
            load(write_fixture(plain).path())
                .unwrap()
                .identity
                .normalized_definition()
        );
    }

    /// Names which layer produced `error`, for a plain string comparison.
    /// `matches!` would work too, but its untaken arm is an untaken branch no
    /// single always-matching fixture can cover; a discriminant string
    /// carries the same fact without an uncoverable branch, and every arm
    /// below is exercised across this module's fixtures.
    fn layer(error: &GiwriError) -> &'static str {
        match error {
            GiwriError::Composition(_) => "composition",
            GiwriError::Definition(_) => "definition",
            GiwriError::Admission(_) => "admission",
            GiwriError::Normalization(_) => "normalization",
            GiwriError::Cli(_) => "cli",
            GiwriError::Lore(_) => "lore",
            GiwriError::Exec(_) => "exec",
        }
    }

    #[test]
    fn a_composition_refusal_is_its_own_layer() {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/composed-feature-loop/rituals/sdlc.ritual.toml");
        assert_eq!(layer(&load(&parent).unwrap_err()), "composition");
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

    #[test]
    fn a_validation_refusal_names_its_layer() {
        let text = MINIMAL.replace("entries = [\"only\"]", "entries = [\"other\"]");
        let error = load(write_fixture(&text).path()).unwrap_err();
        assert_eq!(
            (layer(&error), error.location()),
            ("admission", "ritual.entries")
        );
        assert!(error.to_string().contains("'other'"));
    }

    /// The producer-routed surface is gone: a `0.5.1` document is an
    /// unsupported schema, not a second surface.
    #[test]
    fn a_producer_routed_document_is_an_unsupported_schema() {
        let text = MINIMAL.replace(giwri_grammar::SCHEMA_VERSION, "0.5.1");
        let error = load(write_fixture(&text).path()).unwrap_err();
        assert_eq!(
            (layer(&error), error.location()),
            ("definition", "giwri_schema")
        );
        assert!(
            error
                .to_string()
                .contains("unsupported schema version '0.5.1'")
        );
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
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n",
        ));
        let error = load(file.path()).unwrap_err();
        assert_eq!(layer(&error), "normalization");
        assert_eq!(error.location(), "metadata.started_at");
    }

    #[test]
    fn an_orphaned_fault_rule_target_surfaces_as_a_located_definition_error() {
        let file = write_fixture(concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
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
        let file = write_fixture(concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"anywhere\", \"below\", \"examples\", \"ritual.toml\"]\n"
        ));
        let config = load_project(file.path()).unwrap();
        assert_eq!(config.project.name, "p");

        let broken = write_fixture(giwri_grammar::schema_line!());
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
    /// for an authored Ritual is the consumer-declared `0.6.0` surface.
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
            let outcome = load(&ritual);
            let description = format!(
                "{} must load at the current schema: {outcome:?}",
                ritual.display()
            );
            assert!(outcome.is_ok(), "{description}");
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

    /// A composed example has no `ritual.toml`: its parent loads through
    /// the live loader under every fill its `giwri.toml` binds, each fill
    /// loads on its own, and so does the inline twin (review 2, nit 6).
    #[test]
    fn every_shipped_composed_example_loads_with_its_fills() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut parents = 0;
        for entry in fs::read_dir(&examples).expect("the examples directory ships with the repo") {
            let example = entry.expect("a readable directory entry").path();
            let Ok(text) = fs::read_to_string(example.join("giwri.toml")) else {
                continue;
            };
            let config = giwri_grammar::ProjectConfig::parse(&text).expect("a shipped manifest");
            let project = LiveProject {
                root: &example,
                config: &config,
            };
            for binding in config.rituals.values() {
                let path = example.join(binding.path.as_str());
                let shown = path.display().to_string();
                let loaded = load_live(&path, Some(project));
                assert!(loaded.is_ok(), "{shown}: {loaded:?}");
                let composes = loaded.is_ok_and(|loaded| loaded.composed.is_some());
                assert_eq!(composes, !binding.fill.is_empty(), "{shown}");
                parents += usize::from(!binding.fill.is_empty());
                load(&path).map_or_else(
                    |error| assert_eq!(crate::error_code::code(&error), "missing_fill"),
                    |standalone| assert!(standalone.composed.is_none()),
                );
            }
            if let Ok(inline) = fs::read_to_string(example.join("rituals/inline.ritual.toml")) {
                load_text(inline).expect("the inline twin loads");
            }
        }
        assert!(parents >= 1, "the composed example was found: {parents}");
    }

    fn pinned_store() -> (
        tempfile::TempDir,
        giwri_store::ContentStore<giwri_store::LocalObjectStore>,
    ) {
        let directory = tempfile::TempDir::new().unwrap();
        let objects = giwri_store::LocalObjectStore::create(directory.path()).unwrap();
        (directory, giwri_store::ContentStore::new(objects))
    }

    fn example(file: &str) -> String {
        fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples/composed-feature-loop/rituals")
                .join(file),
        )
        .unwrap()
    }

    fn preserved(
        content: &giwri_store::ContentStore<giwri_store::LocalObjectStore>,
        text: &str,
    ) -> ContentDigest {
        content
            .preserve(DigestDomain::DefinitionText, text.as_bytes())
            .unwrap()
            .digest()
    }

    fn pin(
        content: &giwri_store::ContentStore<giwri_store::LocalObjectStore>,
        build: &str,
        test: &str,
        flattened: ContentDigest,
    ) -> PinnedComposition {
        let name = |value: &str| Name::new(value).unwrap();
        PinnedComposition::new(
            flattened,
            vec![
                PinnedFill::new(name("build"), preserved(content, build)),
                PinnedFill::new(name("test"), preserved(content, test)),
            ],
        )
        .unwrap()
    }

    /// The pinned loader composes exactly the texts a run pinned, refuses
    /// a flattened identity they do not reproduce, and locates a pinned
    /// fill's refusal at `fill <alcove> (pinned <digest>)`.
    #[test]
    fn the_pinned_loader_composes_only_what_the_run_pinned() {
        let (_directory, content) = pinned_store();
        let (parent, build, test) = (
            example("sdlc.ritual.toml"),
            example("build.ritual.toml"),
            example("test.ritual.toml"),
        );
        let root = preserved(&content, &parent);
        let fills = BTreeMap::from([
            (Name::new("build").unwrap(), build.as_str()),
            (Name::new("test").unwrap(), test.as_str()),
        ]);
        let flattened = Composition::compose(&parent, &fills)
            .unwrap()
            .flattened_definition();
        let pinned = pin(&content, &build, &test, flattened);
        let loaded = load_pinned(&content, root, Some(&pinned)).unwrap();
        assert_eq!(loaded.pinned_composition(), Some(pinned.clone()));
        assert_eq!(loaded.fill_texts().len(), 2);

        let wrong = PinnedComposition::new(
            ContentDigest::compute(DigestDomain::NormalizedDefinition, b"another"),
            pinned.fills().to_vec(),
        )
        .unwrap();
        assert!(matches!(
            load_pinned(&content, root, Some(&wrong)),
            Err(PinnedLoadError::Text(reason)) if reason.contains("flattened-definition")
        ));

        let broken = build.replace("result = \"compile\"", "result = \"nothing\"");
        let spoiled = pin(&content, &broken, &test, flattened);
        let label = format!(
            "fill build (pinned {})",
            spoiled.fills()[0].definition_text()
        );
        assert!(matches!(
            load_pinned(&content, root, Some(&spoiled)),
            Err(PinnedLoadError::Refused(error))
                if error.file() == Some(label.as_str()) && error.to_string().starts_with(&label)
        ));
        let partial = PinnedComposition::new(flattened, pinned.fills()[..1].to_vec()).unwrap();
        assert!(matches!(
            load_pinned(&content, root, Some(&partial)),
            Err(PinnedLoadError::Refused(error)) if error.file().is_none()
        ));

        let absent = PinnedComposition::new(
            flattened,
            vec![PinnedFill::new(
                Name::new("build").unwrap(),
                ContentDigest::compute(DigestDomain::DefinitionText, b"never preserved"),
            )],
        )
        .unwrap();
        assert!(matches!(
            load_pinned(&content, root, Some(&absent)),
            Err(PinnedLoadError::Text(_))
        ));
    }

    /// Schema 1 and 2 runs, plain and standalone, load through the pinned
    /// loader with no fill.
    #[test]
    fn the_pinned_loader_loads_plain_and_standalone_runs_with_no_fill() {
        let (_directory, content) = pinned_store();
        let build = example("build.ritual.toml");
        let standalone = load_pinned(&content, preserved(&content, &build), None).unwrap();
        assert!(standalone.composed.is_none());
        let plain = load_pinned(&content, preserved(&content, MINIMAL), None).unwrap();
        assert!(plain.fill_texts().is_empty());
        let parent = preserved(&content, &example("sdlc.ritual.toml"));
        assert!(matches!(
            load_pinned(&content, parent, None),
            Err(PinnedLoadError::Refused(_))
        ));
        let binary = content
            .preserve(DigestDomain::DefinitionText, &[0xff, 0xfe])
            .unwrap()
            .digest();
        assert!(matches!(
            load_pinned(&content, binary, None),
            Err(PinnedLoadError::Text(_))
        ));
    }
}
