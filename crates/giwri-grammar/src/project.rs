//! `giwri.toml`: tracked project configuration.
//!
//! This file is the single authority for Capture boundaries and never
//! contains Ritual definitions. Its include/exclude entries are the same node
//! scopes bindings use — one named node and everything beneath it, refined by
//! the narrower scope — not a glob pattern language. A gitignore-style
//! trailing slash is accepted and means nothing extra: `src` and `src/` are
//! one entry.
//!
//! Capture is preservation-first. If the author omits `[capture]`, or declares
//! `[capture]` without `include`, the effective boundary is the whole mutable
//! project root except engine-reserved paths. An explicit `include = []`
//! instead means "capture no project content". The distinction is preserved in
//! the parsed model so elaboration can apply the safe whole-root default rather
//! than collapsing omission into an empty selection.
//!
//! A boundary entry that is algebraically valid but has no effect is a
//! warning, not a rejection: [`Capture::useless_narrowing`] names each inert
//! exclude entry and each include some exclude empties, and callers report
//! them without failing the parse. It reads the emptied include from
//! [`crate::capture_disposition::disposition`] rather than deciding coverage
//! again for itself.

use crate::capture_disposition::{ExcludeIndex, NodeDisposition, disposition};
use crate::document::{DomainSchemas, SchemaVersion, read_schema_version};
use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::path_overlap::capture_containment;
use crate::reader::{Result, TableReader, ValueReader, parse_document};
use crate::scope::CapturePattern;
use crate::vocabulary::documents::{PROJECT_MANIFEST, SCHEMA_KEY};
use crate::vocabulary::project_config::{capture, project, ritual_binding};
use giwri_domain::{LogicalPath, ProjectId, RecordId, RecordKind};
use std::collections::BTreeMap;
use std::fmt;

/// What a project declares about itself: its durable identity, and the human
/// label beside it.
///
/// The `name` is a description, not a GIWRI identity, so it is not constrained
/// to the authored name vocabulary. The `id` is the identity, minted by
/// `giwri init` and required: it is what every authority-bearing observation
/// this project records attributes to, and a project that declares none could
/// not be told apart from any other in a store several projects reach.
///
/// It is a **claim** — an assertion by whoever holds the project, honoured
/// because they are entitled to make it, and never a credential. Editing it is
/// possible and is nobody's route to anything: attribution is not
/// authorization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// The project's durable identity, preserved by every copy of the
    /// directory and reminted only by a declared fork.
    pub id: ProjectId,
    pub name: String,
}

impl Project {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let id = reader.required(project::ID)?.project_identity()?;
        let name = reader.required(project::NAME)?.string()?.to_owned();
        reader.finish()?;
        Ok(Self { id, name })
    }
}

/// The authored Capture boundary.
///
/// `include = None` means the author omitted `include`, which elaborates to
/// the whole mutable project root (excluding engine-reserved paths). An
/// explicit `include = []` is represented as `Some(Vec::new())` and means an
/// intentionally empty Capture. Narrower excludes refine either the implicit
/// whole-root selection or an explicit include set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capture {
    pub include: Option<Vec<CapturePattern>>,
    /// Narrower excludes refine the effective include boundary.
    pub exclude: Vec<CapturePattern>,
}

impl Capture {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let include = read_optional_patterns(&mut reader, capture::INCLUDE)?;
        let exclude = read_optional_patterns(&mut reader, capture::EXCLUDE)?.unwrap_or_default();
        reader.finish()?;
        Ok(Self { include, exclude })
    }

    /// Whether the author relies on the preservation-first whole-root default.
    #[must_use]
    pub const fn uses_default_whole_root(&self) -> bool {
        self.include.is_none()
    }

    /// The authored Capture entries that are algebraically valid but capture
    /// or narrow nothing.
    ///
    /// This is a warning surface, never a rejection: each entry below is a
    /// well-formed scope the author plainly meant to have an effect, and
    /// silently keeping an inert one is worse than saying so loudly.
    ///
    /// Two independent facts are reported, each located at the entry it is
    /// about and each settled over *every* include:
    ///
    /// - an exclude that stands in no containment relation to any include
    ///   narrows nothing (and neither does any exclude beside an explicit
    ///   `include = []`). An exclude that refines *or* empties even one
    ///   include has an effect and is never itself warned about.
    /// - an include some exclude swallows entirely captures nothing, whether
    ///   or not that same exclude usefully refines a different include.
    ///
    /// Under the preservation-first whole-root default every valid exclude
    /// refines the root and there is no authored include to empty, so an
    /// omitted `include` never produces a warning.
    #[must_use]
    pub fn useless_narrowing(&self) -> Vec<CaptureWarning> {
        let Some(include) = self.include.as_ref() else {
            return Vec::new();
        };
        let mut warnings = Vec::new();
        for (index, exclude) in self.exclude.iter().enumerate() {
            if let Some(kind) = inert_exclude(include, exclude) {
                warnings.push(CaptureWarning::new(
                    format!("capture.exclude[{index}]"),
                    kind,
                ));
            }
        }
        for (index, entry) in include.iter().enumerate() {
            // An include entry covers itself, so the relation answers either
            // `Included` or `Excluded` here: an empty grant cannot arise inside
            // a loop over a non-empty include set, and neither can `Traverse`
            // or `Unmapped`. The warning carries the pattern rather than the
            // index, so the authored position is resolved to the entry it
            // names — the first exclude in authored order that covers it.
            if let NodeDisposition::Excluded {
                by: ExcludeIndex::Authored(by),
            } = disposition(self, entry)
            {
                warnings.push(CaptureWarning::new(
                    format!("capture.include[{index}]"),
                    CaptureWarningKind::IncludeEntirelyExcluded {
                        include: entry.clone(),
                        exclude: self.exclude[by].clone(),
                    },
                ));
            }
        }
        warnings
    }
}

/// Why one exclude entry narrows nothing against an explicit include set, or
/// `None` when it stands in some containment relation to at least one include
/// and therefore has an effect on the boundary.
fn inert_exclude(
    include: &[CapturePattern],
    exclude: &CapturePattern,
) -> Option<CaptureWarningKind> {
    if include.is_empty() {
        return Some(CaptureWarningKind::ExcludeRefinesEmptyCapture(
            exclude.clone(),
        ));
    }
    if include
        .iter()
        .any(|pattern| capture_containment(exclude, pattern).is_some())
    {
        return None;
    }
    Some(CaptureWarningKind::ExcludeRefinesNoInclude(exclude.clone()))
}

/// What is uselessly narrow about one authored Capture entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureWarningKind {
    /// `include = []` is an intentionally empty Capture, so this exclude has
    /// no boundary left to refine.
    ExcludeRefinesEmptyCapture(CapturePattern),
    /// The exclude is disjoint from every explicit include.
    ExcludeRefinesNoInclude(CapturePattern),
    /// An exclude equals or contains this include, emptying it rather than
    /// refining it, so the include captures nothing.
    IncludeEntirelyExcluded {
        include: CapturePattern,
        exclude: CapturePattern,
    },
}

impl fmt::Display for CaptureWarningKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExcludeRefinesEmptyCapture(exclude) => write!(
                f,
                "exclude '{exclude}' refines an explicitly empty capture (include = []) and narrows nothing"
            ),
            Self::ExcludeRefinesNoInclude(exclude) => write!(
                f,
                "exclude '{exclude}' refines no include pattern and narrows nothing"
            ),
            Self::IncludeEntirelyExcluded { include, exclude } => write!(
                f,
                "include '{include}' is entirely excluded by '{exclude}' and captures nothing"
            ),
        }
    }
}

/// A Capture boundary entry that is valid but has no effect, located at the
/// authored `exclude` or `include` entry it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureWarning {
    location: String,
    kind: CaptureWarningKind,
}

impl CaptureWarning {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: CaptureWarningKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    /// The authored key path that has no effect, such as
    /// `capture.exclude[1]` or `capture.include[0]`.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &CaptureWarningKind {
        &self.kind
    }
}

impl fmt::Display for CaptureWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

fn read_optional_patterns(
    reader: &mut TableReader<'_>,
    key: &'static str,
) -> Result<Option<Vec<CapturePattern>>> {
    let Some(entry) = reader.optional(key) else {
        return Ok(None);
    };
    let mut patterns = Vec::new();
    for pattern in entry.array()? {
        patterns.push(pattern.capture_pattern()?);
    }
    Ok(Some(patterns))
}

/// One project-facing Ritual alias, binding a tracked document to the durable
/// history identities that carry its authority.
///
/// A Grimoire is a portable historical entity that floats across projects: a
/// project *consumes* one and never owns its identity. That is why binding is
/// ordinary project configuration rather than a history-authority record —
/// `history-authority-record-shape-sketch.md`, "Project binding is ordinary
/// `giwri.toml` configuration".
///
/// The `GrimoireId` and `BloodlineId` are the durable references; the alias and
/// the name of any Bloodline are display affordances that carry no identity.
/// `default_bloodline` is optional because a Grimoire may be consumed for
/// inspection without the project maintaining a continuation through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RitualBinding {
    /// The tracked document's project-root-relative path.
    pub path: LogicalPath,
    /// The authoritative Grimoire this alias consumes.
    pub grimoire: RecordId,
    /// The Bloodline ordinary operations select through, when the project
    /// maintains one.
    pub default_bloodline: Option<RecordId>,
}

impl RitualBinding {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let path = reader.required(ritual_binding::PATH)?.logical_path()?;
        let grimoire = reader
            .required(ritual_binding::GRIMOIRE)?
            .record_reference(RecordKind::Grimoire)?;
        let default_bloodline = reader
            .optional(ritual_binding::DEFAULT_BLOODLINE)
            .map(|entry| entry.record_reference(RecordKind::Bloodline))
            .transpose()?;
        reader.finish()?;
        Ok(Self {
            path,
            grimoire,
            default_bloodline,
        })
    }
}

/// A parsed `giwri.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectConfig {
    /// The authored `giwri_schema`, exactly as declared. `giwri.toml` and the
    /// Ritual root documents are one authored surface across several files,
    /// so they declare one constant under one key.
    pub schema_version: SchemaVersion,
    /// The per-domain versions [`Self::schema_version`] selects; this file's
    /// own surface is [`DomainSchemas::project`].
    pub schemas: DomainSchemas,
    pub project: Project,
    /// Authored Capture narrowing. Omission preserves the whole-root default.
    pub capture: Capture,
    /// Project-facing Ritual aliases, by alias. A project that consumes no
    /// Grimoire declares none, which is an ordinary state rather than a
    /// missing one.
    pub rituals: BTreeMap<String, RitualBinding>,
}

impl ProjectConfig {
    /// The alias whose binding tracks `path`, if the project declares one.
    ///
    /// A path is bound at most once: [`Self::parse`] refuses a second alias
    /// naming the same document, because two aliases claiming one file would
    /// make every path-addressed operation ambiguous.
    #[must_use]
    pub fn binding_for_path(&self, path: &LogicalPath) -> Option<(&str, &RitualBinding)> {
        self.rituals
            .iter()
            .find(|(_, binding)| &binding.path == path)
            .map(|(alias, binding)| (alias.as_str(), binding))
    }
}

impl ProjectConfig {
    /// Parses a `giwri.toml` project configuration document.
    ///
    /// # Errors
    ///
    /// Returns [`DefinitionError`] locating the first authored key that is not
    /// well-formed TOML, is unknown, is missing, has the wrong type, or is not
    /// a usable Capture scope.
    pub fn parse(text: &str) -> std::result::Result<Self, DefinitionError> {
        let document = parse_document(PROJECT_MANIFEST, text)?;
        let mut reader = TableReader::new("", &document);
        let (schema_version, schemas) = read_schema_version(&reader.required(SCHEMA_KEY)?)?;
        let project = Project::parse(&reader.required(project::TABLE)?)?;
        let capture = match reader.optional(capture::TABLE) {
            Some(entry) => Capture::parse(&entry)?,
            None => Capture::default(),
        };
        let rituals = match reader.optional(ritual_binding::TABLE) {
            Some(entry) => read_bindings(&entry)?,
            None => BTreeMap::new(),
        };
        reader.finish()?;
        Ok(Self {
            schema_version,
            schemas,
            project,
            capture,
            rituals,
        })
    }
}

/// Reads the `[ritual.<alias>]` binding tables, refusing two aliases that claim
/// one document.
fn read_bindings(value: &ValueReader<'_>) -> Result<BTreeMap<String, RitualBinding>> {
    let table = value.table()?;
    let mut bindings: BTreeMap<String, RitualBinding> = BTreeMap::new();
    for (alias, entry) in table.entries() {
        let binding = RitualBinding::parse(&entry)?;
        if let Some((claimed, _)) = bindings.iter().find(|(_, held)| held.path == binding.path) {
            return Err(entry.error(DefinitionErrorKind::DuplicateTrackedPath {
                path: binding.path.as_str().to_owned(),
                claimed: claimed.clone(),
            }));
        }
        bindings.insert(alias.to_owned(), binding);
    }
    Ok(bindings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SCHEMA_VERSION;
    use crate::error::DefinitionErrorKind;
    use crate::scope::CapturePatternError;
    use giwri_domain::{LogicalPathError, ProjectIdError};

    /// The `giwri.toml` example of `docs/authored-surface-schema.md`.
    const EXAMPLE: &str = r#"giwri_schema = "0.4.0"

[project]
id = "01920000-0000-7000-8000-000000000001"
name = "example-service"        # human label; not a GIWRI identity

[capture]
include = [
    "src/",                     # a node and everything beneath it
    "Cargo.toml",               # same rule; nothing is beneath a file
]
exclude = [
    "target/",
    "src/generated/",           # narrower exclude refines broader include
]
"#;

    /// Renders one authored table body from an enumerated `(key, value)` list,
    /// pinning that the list is exactly the key set the grammar declares for
    /// that table. A key added to the grammar and not to this list — or the
    /// reverse — fails here rather than silently leaving a key unexercised.
    fn body(table: &str, declared: &[&str], spelled: &[(&str, &str)]) -> String {
        let keys: Vec<&str> = spelled.iter().map(|(key, _)| *key).collect();
        assert_eq!(
            keys.as_slice(),
            declared,
            "{table}: the exercised keys are not the declared grammar"
        );
        let mut rendered = String::new();
        for (key, value) in spelled {
            rendered.push_str(key);
            rendered.push_str(" = ");
            rendered.push_str(value);
            rendered.push('\n');
        }
        rendered
    }

    /// The identity the fixture manifests declare. A project identity is a
    /// minted `UUIDv7`; a fixture declares a fixed one so a pinned canonical
    /// body stays byte-identical from run to run.
    const FIXTURE_PROJECT: &str = "01920000-0000-7000-8000-000000000001";
    /// The same identity as the TOML value an authored manifest spells.
    const FIXTURE_PROJECT_VALUE: &str = "\"01920000-0000-7000-8000-000000000001\"";

    const GRIMOIRE_PLACEHOLDER: &str = "\"grimoire:01890000-0000-7000-8000-000000000000\"";
    const BLOODLINE_PLACEHOLDER: &str = "\"bloodline:01890000-0000-7000-8000-000000000000\"";

    /// A `giwri.toml` spelling every key the grammar declares, in every closed
    /// table it declares one for.
    fn every_declared_key() -> String {
        let top_level = [
            SCHEMA_KEY,
            project::TABLE,
            capture::TABLE,
            ritual_binding::TABLE,
        ];
        assert_eq!(
            top_level.as_slice(),
            crate::vocabulary::project_config::document::KEYS,
            "the exercised top-level keys are not the declared grammar"
        );
        format!(
            "{SCHEMA_KEY} = \"{SCHEMA_VERSION}\"\n\n[{}]\n{}\n[{}]\n{}\n[{}.build]\n{}",
            project::TABLE,
            body(
                "[project]",
                project::KEYS,
                &[
                    (project::ID, FIXTURE_PROJECT_VALUE),
                    (project::NAME, "\"demo\""),
                ],
            ),
            capture::TABLE,
            body(
                "[capture]",
                capture::KEYS,
                &[
                    (capture::INCLUDE, "[\"src/\"]"),
                    (capture::EXCLUDE, "[\"src/generated/\"]"),
                ],
            ),
            ritual_binding::TABLE,
            body(
                "[ritual.<alias>]",
                ritual_binding::KEYS,
                &[
                    (ritual_binding::PATH, "\"rituals/ci.toml\""),
                    (ritual_binding::GRIMOIRE, GRIMOIRE_PLACEHOLDER),
                    (ritual_binding::DEFAULT_BLOODLINE, BLOODLINE_PLACEHOLDER),
                ],
            ),
        )
    }

    /// The parser accepts exactly the grammar: every declared key is claimed,
    /// so a document spelling all of them is admitted.
    #[test]
    fn a_manifest_spelling_every_declared_key_parses() {
        let config = ProjectConfig::parse(&every_declared_key())
            .expect("every key the grammar declares is one the parser claims");
        assert_eq!(config.project.name, "demo");
        assert_eq!(config.project.id.to_string(), FIXTURE_PROJECT);
        assert_eq!(config.capture.include, Some(vec![pattern("src/")]));
        assert_eq!(config.rituals.len(), 1);
    }

    /// And the other half: a key the grammar does not declare is refused,
    /// wherever the closed table it was written into sits.
    #[test]
    fn one_undeclared_key_in_any_closed_table_is_refused() {
        let base = every_declared_key();
        let cases = [
            ("top level", format!("{base}\nstray = 1\n"), "stray"),
            (
                "[project]",
                base.replace(
                    &format!("[{}]\n", project::TABLE),
                    &format!("[{}]\nstray = 1\n", project::TABLE),
                ),
                "stray",
            ),
            (
                "[capture]",
                base.replace(
                    &format!("[{}]\n", capture::TABLE),
                    &format!("[{}]\nstray = 1\n", capture::TABLE),
                ),
                "stray",
            ),
            (
                "[ritual.<alias>]",
                base.replace(
                    &format!("[{}.build]\n", ritual_binding::TABLE),
                    &format!("[{}.build]\nstray = 1\n", ritual_binding::TABLE),
                ),
                "stray",
            ),
        ];
        for (table, text, key) in cases {
            let error =
                ProjectConfig::parse(&text).expect_err("a closed table admitted an undeclared key");
            assert_eq!(
                error.kind(),
                &DefinitionErrorKind::UnknownKey(key.to_owned()),
                "{table}"
            );
        }
    }

    /// The alias level of `[ritual]` is not a key set: an alias is an authored
    /// name the grammar deliberately does not enumerate.
    #[test]
    fn the_ritual_alias_level_admits_any_authored_alias() {
        let text = every_declared_key().replace(
            &format!("[{}.build]", ritual_binding::TABLE),
            &format!("[{}.an-unenumerated-alias]", ritual_binding::TABLE),
        );
        let config = ProjectConfig::parse(&text).expect("an alias is a name, not a declared key");
        assert!(config.rituals.contains_key("an-unenumerated-alias"));
    }

    fn pattern(value: &str) -> CapturePattern {
        CapturePattern::new(value).unwrap()
    }

    fn generated(kind: RecordKind) -> String {
        RecordId::generate(kind).to_string()
    }

    fn bound(bindings: &str) -> String {
        format!(
            "giwri_schema = \"0.4.0\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n\n{bindings}"
        )
    }

    /// A project consumes a Grimoire through an ordinary configuration alias.
    /// The IDs are the durable references; the alias is a display affordance.
    #[test]
    fn a_project_binds_a_tracked_document_to_the_identities_that_carry_its_authority() {
        let grimoire = generated(RecordKind::Grimoire);
        let bloodline = generated(RecordKind::Bloodline);
        let config = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"rituals/review.toml\"\ngrimoire = \"{grimoire}\"\ndefault_bloodline = \"{bloodline}\"\n"
        )))
        .unwrap();

        let binding = &config.rituals["review"];
        assert_eq!(binding.path.as_str(), "rituals/review.toml");
        assert_eq!(binding.grimoire.to_string(), grimoire);
        assert_eq!(
            binding.default_bloodline.map(|id| id.to_string()),
            Some(bloodline)
        );
        assert_eq!(
            config
                .binding_for_path(&LogicalPath::new("rituals/review.toml").unwrap())
                .map(|(alias, _)| alias),
            Some("review"),
            "a path-addressed command resolves its binding by the path it was given"
        );
        assert_eq!(
            config.binding_for_path(&LogicalPath::new("rituals/other.toml").unwrap()),
            None
        );
    }

    /// A Grimoire may be consumed without the project maintaining a
    /// continuation through it, so the default Bloodline is genuinely optional
    /// rather than an empty value.
    #[test]
    fn a_binding_may_name_a_grimoire_without_naming_a_default_bloodline() {
        let grimoire = generated(RecordKind::Grimoire);
        let config = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"r.toml\"\ngrimoire = \"{grimoire}\"\n"
        )))
        .unwrap();
        assert_eq!(config.rituals["review"].default_bloodline, None);
    }

    /// Declaring no binding is an ordinary state: not every project consumes a
    /// Grimoire, and the documented example above declares none.
    #[test]
    fn a_project_that_consumes_no_grimoire_declares_no_binding() {
        assert!(ProjectConfig::parse(EXAMPLE).unwrap().rituals.is_empty());
        assert_eq!(
            ProjectConfig::parse(EXAMPLE)
                .unwrap()
                .binding_for_path(&LogicalPath::new("anything.toml").unwrap()),
            None
        );
    }

    #[test]
    fn a_project_may_bind_several_rituals() {
        let one = generated(RecordKind::Grimoire);
        let two = generated(RecordKind::Grimoire);
        let config = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"a.toml\"\ngrimoire = \"{one}\"\n\n[ritual.deploy]\npath = \"b.toml\"\ngrimoire = \"{two}\"\n"
        )))
        .unwrap();
        assert_eq!(
            config.rituals.keys().collect::<Vec<_>>(),
            vec!["deploy", "review"],
            "aliases are held in one canonical order"
        );
    }

    /// The binding surface is closed like every other authored surface.
    #[test]
    fn a_binding_refuses_a_key_it_does_not_define() {
        let grimoire = generated(RecordKind::Grimoire);
        let error = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"r.toml\"\ngrimoire = \"{grimoire}\"\nhead = \"whatever\"\n"
        )))
        .unwrap_err();
        assert_eq!(error.location(), "ritual.review.head");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnknownKey("head".to_owned())
        );
    }

    #[test]
    fn a_binding_requires_the_path_and_the_grimoire_it_consumes() {
        let grimoire = generated(RecordKind::Grimoire);
        for (body, missing) in [
            (format!("grimoire = \"{grimoire}\"\n"), "ritual.review.path"),
            ("path = \"r.toml\"\n".to_owned(), "ritual.review.grimoire"),
        ] {
            let error =
                ProjectConfig::parse(&bound(&format!("[ritual.review]\n{body}"))).unwrap_err();
            assert_eq!(error.location(), missing);
            assert_eq!(error.kind(), &DefinitionErrorKind::MissingKey);
        }
    }

    /// A binding reference is durable authority, so the record family it names
    /// is checked rather than assumed: a Bloodline where the Grimoire belongs
    /// would otherwise be discovered only when history refused it.
    #[test]
    fn a_binding_reference_must_name_a_record_of_the_family_its_key_declares() {
        let grimoire = generated(RecordKind::Grimoire);
        let bloodline = generated(RecordKind::Bloodline);

        let swapped = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"r.toml\"\ngrimoire = \"{bloodline}\"\n"
        )))
        .unwrap_err();
        assert_eq!(swapped.location(), "ritual.review.grimoire");
        assert_eq!(
            swapped.kind(),
            &DefinitionErrorKind::UnexpectedRecordKind {
                expected: RecordKind::Grimoire,
                found: RecordKind::Bloodline,
            }
        );

        let other = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"r.toml\"\ngrimoire = \"{grimoire}\"\ndefault_bloodline = \"{grimoire}\"\n"
        )))
        .unwrap_err();
        assert_eq!(other.location(), "ritual.review.default_bloodline");
        assert_eq!(
            other.kind(),
            &DefinitionErrorKind::UnexpectedRecordKind {
                expected: RecordKind::Bloodline,
                found: RecordKind::Grimoire,
            }
        );
    }

    #[test]
    fn a_binding_reference_must_be_a_record_identity_at_all() {
        let error = ProjectConfig::parse(&bound(
            "[ritual.review]\npath = \"r.toml\"\ngrimoire = \"not-an-identity\"\n",
        ))
        .unwrap_err();
        assert_eq!(error.location(), "ritual.review.grimoire");
        assert!(matches!(
            error.kind(),
            DefinitionErrorKind::MalformedRecordReference(_)
        ));
    }

    #[test]
    fn a_binding_path_must_be_portable() {
        let grimoire = generated(RecordKind::Grimoire);
        let error = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"/absolute.toml\"\ngrimoire = \"{grimoire}\"\n"
        )))
        .unwrap_err();
        assert_eq!(error.location(), "ritual.review.path");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::InvalidTrackedPath(LogicalPathError::Absolute)
        );
    }

    /// One tracked path resolves to one binding or every path-addressed
    /// operation becomes ambiguous. This is the new expression of the M1
    /// store's "one path is tracked at most once".
    #[test]
    fn one_document_is_bound_at_most_once() {
        let one = generated(RecordKind::Grimoire);
        let two = generated(RecordKind::Grimoire);
        let error = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"r.toml\"\ngrimoire = \"{one}\"\n\n[ritual.second]\npath = \"r.toml\"\ngrimoire = \"{two}\"\n"
        )))
        .unwrap_err();
        assert_eq!(error.location(), "ritual.second");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::DuplicateTrackedPath {
                path: "r.toml".to_owned(),
                claimed: "review".to_owned(),
            }
        );
    }

    #[test]
    fn the_binding_table_must_be_a_table_of_tables() {
        assert!(matches!(
            ProjectConfig::parse("giwri_schema = \"0.4.0\"\nritual = 3\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n")
                .unwrap_err()
                .kind(),
            DefinitionErrorKind::UnexpectedType { .. }
        ));
        assert!(matches!(
            ProjectConfig::parse(&bound("[ritual]\nreview = 3\n"))
                .unwrap_err()
                .kind(),
            DefinitionErrorKind::UnexpectedType { .. }
        ));
    }

    #[test]
    fn the_documented_project_configuration_parses() {
        let config = ProjectConfig::parse(EXAMPLE).unwrap();
        assert_eq!(config.schema_version.to_string(), SCHEMA_VERSION);
        // The `0.2.0` row moves the project surface, and it is the surface's
        // first breaking move: `[project].id` is required, so a manifest
        // accepted before it is refused after it.
        assert_eq!(config.schemas.project.to_string(), "0.2.0");
        assert_eq!(
            config.project,
            Project {
                id: FIXTURE_PROJECT.parse().expect("a project identity"),
                name: "example-service".to_owned()
            }
        );
        assert_eq!(
            config.capture,
            Capture {
                include: Some(vec![pattern("src/"), pattern("Cargo.toml")]),
                exclude: vec![pattern("target/"), pattern("src/generated/")],
            }
        );
        let include = config.capture.include.as_ref().unwrap();
        assert_eq!(include[0].path().as_str(), "src");
        assert_eq!(include[1].path().as_str(), "Cargo.toml");

        let copy = config.clone();
        assert_eq!(copy, config);
        assert!(format!("{config:?}").contains("example-service"));
    }

    #[test]
    fn omission_and_explicit_empty_capture_are_distinct() {
        let omitted =
            ProjectConfig::parse("giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n").unwrap();
        assert!(omitted.capture.uses_default_whole_root());
        assert!(omitted.capture.exclude.is_empty());

        let capture_without_include = ProjectConfig::parse(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\nexclude = [\"target/\"]\n",
        )
        .unwrap();
        assert!(capture_without_include.capture.uses_default_whole_root());
        assert_eq!(
            capture_without_include.capture.exclude,
            vec![pattern("target/")]
        );

        let empty = ProjectConfig::parse(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = []\n",
        )
        .unwrap();
        assert_eq!(empty.capture.include, Some(Vec::new()));
        assert!(empty.capture.exclude.is_empty());
        assert!(!empty.capture.uses_default_whole_root());
    }

    fn capture(include: Option<&[&str]>, exclude: &[&str]) -> Capture {
        Capture {
            include: include.map(|entries| entries.iter().copied().map(pattern).collect()),
            exclude: exclude.iter().copied().map(pattern).collect(),
        }
    }

    #[test]
    fn an_effective_narrowing_is_never_warned_about() {
        assert!(
            capture(None, &["target/", "docs/"])
                .useless_narrowing()
                .is_empty(),
            "every valid exclude refines the whole-root default"
        );
        assert!(
            capture(Some(&["src/", "Cargo.toml"]), &["src/generated/"])
                .useless_narrowing()
                .is_empty()
        );
        assert!(
            capture(Some(&["src/"]), &[]).useless_narrowing().is_empty(),
            "an empty exclude list has no entry to locate"
        );
        assert!(
            capture(Some(&[]), &[]).useless_narrowing().is_empty(),
            "an intentionally empty capture is not itself a warning"
        );
    }

    #[test]
    fn an_exclude_over_an_intentionally_empty_capture_is_warned_about() {
        let warnings = capture(Some(&[]), &["target/"]).useless_narrowing();
        assert_eq!(
            warnings,
            vec![CaptureWarning::new(
                "capture.exclude[0]",
                CaptureWarningKind::ExcludeRefinesEmptyCapture(pattern("target/"))
            )]
        );
        assert_eq!(
            warnings[0].to_string(),
            concat!(
                "capture.exclude[0]: exclude 'target/' refines an explicitly empty capture ",
                "(include = []) and narrows nothing"
            )
        );
    }

    #[test]
    fn an_exclude_disjoint_from_every_include_is_warned_about_at_its_own_index() {
        let warnings = capture(Some(&["src/"]), &["src/generated/", "docs/"]).useless_narrowing();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].location(), "capture.exclude[1]");
        assert_eq!(
            warnings[0].kind(),
            &CaptureWarningKind::ExcludeRefinesNoInclude(pattern("docs/"))
        );
        assert_eq!(
            warnings[0].to_string(),
            "capture.exclude[1]: exclude 'docs/' refines no include pattern and narrows nothing"
        );
    }

    #[test]
    fn an_include_some_exclude_empties_is_warned_about_at_its_own_index() {
        let swallowed = capture(Some(&["src/lib.rs"]), &["src/"]).useless_narrowing();
        assert_eq!(
            swallowed,
            vec![CaptureWarning::new(
                "capture.include[0]",
                CaptureWarningKind::IncludeEntirelyExcluded {
                    include: pattern("src/lib.rs"),
                    exclude: pattern("src/"),
                }
            )],
            "the exclude has an effect; the include it empties is what has none"
        );
        assert_eq!(
            swallowed[0].to_string(),
            concat!(
                "capture.include[0]: include 'src/lib.rs' is entirely excluded by 'src/' ",
                "and captures nothing"
            )
        );

        let equal = capture(Some(&["src/"]), &["src/"]).useless_narrowing();
        assert_eq!(
            equal[0].kind(),
            &CaptureWarningKind::IncludeEntirelyExcluded {
                include: pattern("src/"),
                exclude: pattern("src/"),
            },
            "an exclude equal to an include empties it just as completely"
        );

        let alongside =
            capture(Some(&["docs/", "src/lib.rs"]), &["docs/keep.md", "src/"]).useless_narrowing();
        assert_eq!(
            alongside,
            vec![CaptureWarning::new(
                "capture.include[1]",
                CaptureWarningKind::IncludeEntirelyExcluded {
                    include: pattern("src/lib.rs"),
                    exclude: pattern("src/"),
                }
            )],
            "a surviving include is scanned past to reach the emptied one"
        );

        let clone = alongside[0].clone();
        assert_eq!(clone, alongside[0]);
        assert!(format!("{clone:?}").contains("IncludeEntirelyExcluded"));
    }

    /// The reviewed scenario: one exclude that properly refines a broad
    /// include *and* entirely swallows a narrower sibling include. The
    /// exclude is load-bearing and must not be reported as inert; the
    /// swallowed include is what captures nothing.
    #[test]
    fn an_exclude_that_refines_one_include_and_empties_another_is_never_itself_warned_about() {
        let warnings =
            capture(Some(&["src/", "src/vendored/"]), &["src/vendored/"]).useless_narrowing();
        assert_eq!(
            warnings,
            vec![CaptureWarning::new(
                "capture.include[1]",
                CaptureWarningKind::IncludeEntirelyExcluded {
                    include: pattern("src/vendored/"),
                    exclude: pattern("src/vendored/"),
                }
            )]
        );
        assert_eq!(
            warnings[0].to_string(),
            concat!(
                "capture.include[1]: include 'src/vendored/' is entirely excluded by ",
                "'src/vendored/' and captures nothing"
            )
        );
    }

    /// Two excludes cover one include. The warning names the **first** in
    /// authored order, which is the position the relation's `ExcludeIndex`
    /// carries and the one `swallowing_exclude` found before it.
    #[test]
    fn an_include_two_excludes_both_cover_names_the_first_authored_one() {
        let warnings = capture(Some(&["src/lib.rs"]), &["src/", "src/lib.rs"]).useless_narrowing();
        assert_eq!(
            warnings,
            vec![CaptureWarning::new(
                "capture.include[0]",
                CaptureWarningKind::IncludeEntirelyExcluded {
                    include: pattern("src/lib.rs"),
                    exclude: pattern("src/"),
                }
            )]
        );
        assert_eq!(
            warnings[0].to_string(),
            concat!(
                "capture.include[0]: include 'src/lib.rs' is entirely excluded by 'src/' ",
                "and captures nothing"
            )
        );
    }

    #[test]
    fn the_engine_reserved_directories_are_not_configurable() {
        for entry in [".giwri/", ".git/", ".giwri", ".git/config"] {
            let text = format!(
                "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\nexclude = [\"{entry}\"]\n"
            );
            let kind = ProjectConfig::parse(&text).err().unwrap().kind().clone();
            let reserved = if entry.starts_with(".giwri") {
                ".giwri"
            } else {
                ".git"
            };
            assert_eq!(
                (entry, kind),
                (
                    entry,
                    DefinitionErrorKind::InvalidCapturePattern(
                        CapturePatternError::EngineReserved(reserved)
                    )
                )
            );
        }
    }

    #[test]
    fn capture_entries_must_be_portable_relative_scopes() {
        fn capture(entry: &str) -> DefinitionErrorKind {
            let text = format!(
                "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [{entry}]\n"
            );
            ProjectConfig::parse(&text).err().unwrap().kind().clone()
        }

        assert_eq!(
            capture("\"/src/\""),
            DefinitionErrorKind::InvalidCapturePattern(CapturePatternError::Path(
                LogicalPathError::Absolute
            ))
        );
        assert_eq!(
            capture("\"\""),
            DefinitionErrorKind::InvalidCapturePattern(CapturePatternError::Empty)
        );
        assert_eq!(
            capture("1"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
    }

    #[test]
    fn the_configuration_surface_is_closed_and_located() {
        let syntax = ProjectConfig::parse("giwri_schema = ").err().unwrap();
        assert_eq!(syntax.location(), "giwri.toml");
        assert!(syntax.to_string().contains("invalid TOML"));

        let unversioned = ProjectConfig::parse(
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
        )
        .err()
        .unwrap();
        assert_eq!(unversioned.location(), "giwri_schema");
        assert_eq!(unversioned.kind(), &DefinitionErrorKind::MissingKey);

        let version = ProjectConfig::parse("giwri_schema = \"0.7.0\"\n")
            .err()
            .unwrap();
        assert_eq!(
            version.kind(),
            &DefinitionErrorKind::UnsupportedSchemaVersion("0.7.0".to_owned())
        );

        let project = ProjectConfig::parse("giwri_schema = \"0.4.0\"\n")
            .err()
            .unwrap();
        assert_eq!(project.location(), "project");
        assert_eq!(project.kind(), &DefinitionErrorKind::MissingKey);

        // Both required keys are required, and each is missing at its own
        // location: an empty `[project]` names the identity first, and a table
        // that declares only the identity names the label.
        let unidentified = ProjectConfig::parse("giwri_schema = \"0.4.0\"\n[project]\n")
            .err()
            .unwrap();
        assert_eq!(unidentified.location(), "project.id");
        assert_eq!(unidentified.kind(), &DefinitionErrorKind::MissingKey);

        let named = ProjectConfig::parse(&format!(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"{FIXTURE_PROJECT}\"\n"
        ))
        .err()
        .unwrap();
        assert_eq!(named.location(), "project.name");
        assert_eq!(named.kind(), &DefinitionErrorKind::MissingKey);

        // `owner` stands in for the plausible-looking key nothing declares.
        // The sample used to be `id`, which the surface now admits.
        let extra_project = ProjectConfig::parse(&format!(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"{FIXTURE_PROJECT}\"\nname = \"p\"\nowner = 1\n"
        ))
        .err()
        .unwrap();
        assert_eq!(extra_project.location(), "project.owner");
        assert_eq!(
            extra_project.kind(),
            &DefinitionErrorKind::UnknownKey("owner".to_owned())
        );

        let extra_capture = ProjectConfig::parse(concat!(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\nignore = [\"x\"]\n"
        ))
        .err()
        .unwrap();
        assert_eq!(
            extra_capture.kind(),
            &DefinitionErrorKind::UnknownKey("ignore".to_owned())
        );

        // `[ritual]` now holds project-facing binding aliases. It still never
        // holds Ritual definitions: an authored Ritual fragment reaches the
        // binding reader, which requires the keys a binding declares.
        let definition_fragment = ProjectConfig::parse(concat!(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[ritual.summon.build]\ncommand = [\"make\"]\n"
        ))
        .err()
        .unwrap();
        assert_eq!(definition_fragment.location(), "ritual.summon.path");
        assert_eq!(
            definition_fragment.kind(),
            &DefinitionErrorKind::MissingKey,
            "giwri.toml never contains Ritual definitions"
        );

        let mistyped = ProjectConfig::parse("giwri_schema = \"0.4.0\"\nproject = 1\n")
            .err()
            .unwrap();
        assert_eq!(
            mistyped.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        let capture_type = ProjectConfig::parse(
            "giwri_schema = \"0.4.0\"\ncapture = 1\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
        )
        .err()
        .unwrap();
        assert_eq!(
            capture_type.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        let include_type = ProjectConfig::parse(
            "giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = 1\n",
        )
        .err()
        .unwrap();
        assert_eq!(
            include_type.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "an array",
                found: "integer",
            }
        );
    }

    /// A project identity is parsed, not adopted: a value that is not one is a
    /// located refusal rather than a default or a silently carried string.
    #[test]
    fn a_malformed_project_identity_is_refused_where_it_is_declared() {
        for (value, refusal) in [
            ("\"not-a-uuid\"", ProjectIdError::MalformedUuid),
            (
                "\"16fd2706-8baf-433b-82eb-8c7fada847da\"",
                ProjectIdError::NotVersion7,
            ),
        ] {
            let error = ProjectConfig::parse(&format!(
                "giwri_schema = \"0.4.0\"\n[project]\nid = {value}\nname = \"p\"\n"
            ))
            .expect_err("a project identity is a version 7 UUID");
            assert_eq!(error.location(), "project.id");
            assert_eq!(
                error.kind(),
                &DefinitionErrorKind::MalformedProjectIdentity(refusal)
            );
            assert!(error.to_string().contains("project identity"));
        }

        // And it must be a string at all, rather than whatever TOML scalar the
        // author reached for.
        let mistyped =
            ProjectConfig::parse("giwri_schema = \"0.4.0\"\n[project]\nid = 1\nname = \"p\"\n")
                .expect_err("an integer is not a project identity");
        assert_eq!(mistyped.location(), "project.id");
    }

    #[test]
    fn the_project_label_must_be_a_string() {
        let error = ProjectConfig::parse("giwri_schema = \"0.4.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = 1\n")
            .err()
            .unwrap();
        assert_eq!(error.location(), "project.name");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
    }
}
