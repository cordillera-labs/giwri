//! `giwri.toml`: tracked project configuration.
//!
//! This file is the single authority for Capture boundaries and never
//! contains Ritual definitions. Its include/exclude entries are the same node
//! scopes bindings use — one named node and everything beneath it, refined by
//! the narrower scope — not a glob pattern language. A gitignore-style
//! trailing slash is accepted and means nothing extra: `src` and `src/` are
//! one entry.
//!
//! Capture is an explicit allowlist. `include` is the grant, and it is
//! required: a manifest that omits `[capture]`, or declares it without
//! `include`, states no boundary at all and is refused rather than defaulted.
//! `include = []` is the spelling for "capture no project content", so the
//! author who means nothing says so and the author who means something says
//! what. Excludes refine whatever `include` selects.
//!
//! Two classes of path are outside that grant's reach. The engine-reserved
//! directories `.giwri` and `.git` are never captured and may not be named;
//! the project-reserved manifest `giwri.toml` is always captured and may not
//! be excluded, because a Capture that omitted it could not be read back
//! against the grant that produced it. Every `[ritual.<alias>].path` is
//! ordinary project content and must be included by the effective Capture
//! grant. [`crate::vocabulary::reserved::ReservedPaths`] carries only the
//! manifest exception.
//!
//! A boundary entry that is algebraically valid but has no effect is a
//! warning, not a rejection: [`Capture::useless_narrowing`] names each inert
//! exclude entry and each include some exclude empties, and callers report
//! them without failing the parse. It reads the emptied include from
//! [`crate::capture_disposition::disposition`] rather than deciding coverage
//! again for itself.
//!
//! An authored entry that is *refused* rather than warned about is an entry
//! whose stated effect the boundary would not have: an `exclude` reaching the
//! project-reserved manifest is refused here so that no parsed configuration
//! carries an exclude the boundary ignores. A bound Ritual path outside the
//! effective grant (including one excluded by the grant) is likewise refused
//! at its own `path` key.

use crate::capture_disposition::{ExcludeIndex, NodeDisposition, disposition};
use crate::document::{DomainSchemas, SchemaVersion, read_schema_version};
use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::name::Name;
use crate::path_overlap::{Containment, capture_containment};
use crate::reader::{Keyword, Result, TableReader, ValueReader, parse_document};
use crate::scope::CapturePattern;
use crate::vocabulary::documents::{PROJECT_MANIFEST, SCHEMA_KEY};
use crate::vocabulary::project_config::{capture, project, ritual_binding};
use crate::vocabulary::reserved::{ReservedPaths, tracked_scope};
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

/// What a project does about a node beneath its root that the grant maps to
/// nothing at all.
///
/// The key entered the surface at `0.5.0`, so the authored grammar was
/// complete in one bump. The CLI resolves it with the optional machine-local override, then
/// Capture admission applies the result and `giwri status` reports its
/// provenance. It is a *policy* key rather than a boundary key: it never
/// reaches recorded Capture evidence, so changing it changes no observation's
/// bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UnmappedPolicy {
    /// Say so and continue. The project mapping is incomplete, which is an
    /// ordinary state of a project being brought under Capture.
    #[default]
    Warn,
    /// Refuse the admission. A project that has finished stating its boundary
    /// may hold itself to it.
    Refuse,
}

impl Keyword for UnmappedPolicy {
    const EXPECTED: &'static str = "\"warn\", \"refuse\"";

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "warn" => Some(Self::Warn),
            "refuse" => Some(Self::Refuse),
            _ => None,
        }
    }
}

/// The authored Capture boundary: the explicit grant, and what refines it.
///
/// `include` is the grant and it is required — [`ProjectConfig::parse`]
/// refuses a manifest that states none — so there is no default whole root to
/// fall back to and no [`Default`] to reach for. An explicit `include = []` is
/// an intentionally empty Capture; narrower excludes refine whatever the
/// include set selects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    /// The grant. An empty one is the authored statement "capture nothing".
    pub include: Vec<CapturePattern>,
    /// Narrower excludes refine the effective include boundary.
    pub exclude: Vec<CapturePattern>,
    /// What to do about a node the grant maps to nothing. Parsed since `0.5.0`;
    /// the CLI resolves it with the machine-local override before admission or
    /// status classification.
    pub unmapped: UnmappedPolicy,
}

impl Capture {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let include = read_optional_patterns(&mut reader, capture::INCLUDE)?;
        let exclude = read_optional_patterns(&mut reader, capture::EXCLUDE)?.unwrap_or_default();
        let unmapped = reader
            .optional(capture::UNMAPPED)
            .map(|entry| entry.keyword())
            .transpose()?
            .unwrap_or_default();
        reader.finish()?;
        // Last, deliberately: a per-entry `InvalidCapturePattern` and an
        // undeclared key are more specific defects than a missing grant, and
        // reporting the specific one first is the ordering every other `parse`
        // in this file already has.
        let include =
            include.ok_or_else(|| value.error(DefinitionErrorKind::CaptureIncludeRequired))?;
        Ok(Self {
            include,
            exclude,
            unmapped,
        })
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
    /// - an exclude beside an explicit `include = []` has no boundary left to
    ///   refine, and an exclude another exclude already covers removes nothing
    ///   the first did not. An exclude that is merely disjoint from every
    ///   include is **not** among them: under the allowlist that is the
    ///   disposition statement an unmapped-path report reads, not an inert
    ///   entry.
    /// - an include some exclude swallows entirely captures nothing, whether
    ///   or not that same exclude usefully refines a different include.
    ///
    /// The project-reserved paths never reach here. An `exclude` that would
    /// void itself against one does not parse, so there is no warning to raise
    /// and this surface stays a function of the `[capture]` table alone.
    #[must_use]
    pub fn useless_narrowing(&self) -> Vec<CaptureWarning> {
        let include = self.include.as_slice();
        // A selection reserves nothing of its own, and this is an authored
        // `[capture]` table read on its own terms.
        let reserved = ReservedPaths::empty();
        let mut warnings = Vec::new();
        for (index, exclude) in self.exclude.iter().enumerate() {
            if let Some(kind) = inert_exclude(include, &self.exclude, index, exclude) {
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
            } = disposition(self, &reserved, entry)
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

/// Why the exclude entry at `index` removes nothing some other authored entry
/// has not already removed, or `None` when it has an effect of its own.
///
/// At most one answer per entry, and the empty grant short-circuits before
/// anything else: `include = []` is the complete statement "capture nothing",
/// which is the more useful thing to tell an author than that one of their
/// excludes covers another.
///
/// The covered-by tie-break is authored position. Strict containment warns at
/// the *contained* entry whichever order the two were written in, because that
/// is the entry with nothing of its own to remove. Two spellings of one node —
/// `a/` and `a` are one entry under the path-scope algebra, and
/// [`read_optional_patterns`] neither sorts nor dedupes — cover each other, so
/// the later of the two is the one that warns rather than both naming each
/// other.
fn inert_exclude(
    include: &[CapturePattern],
    excludes: &[CapturePattern],
    index: usize,
    exclude: &CapturePattern,
) -> Option<CaptureWarningKind> {
    if include.is_empty() {
        return Some(CaptureWarningKind::ExcludeRefinesEmptyCapture(
            exclude.clone(),
        ));
    }
    let covered_by =
        excludes.iter().enumerate().find(|(other, candidate)| {
            match capture_containment(candidate, exclude) {
                Some(Containment::Contains) => true,
                Some(Containment::Equal) => *other < index,
                _ => false,
            }
        });
    covered_by.map(
        |(_, candidate)| CaptureWarningKind::ExcludeCoveredByExclude {
            exclude: exclude.clone(),
            covered_by: candidate.clone(),
        },
    )
}

/// What is uselessly narrow about one authored Capture entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureWarningKind {
    /// `include = []` is an intentionally empty Capture, so this exclude has
    /// no boundary left to refine.
    ExcludeRefinesEmptyCapture(CapturePattern),
    /// Another authored exclude already covers this one, so it removes
    /// nothing the first did not.
    ExcludeCoveredByExclude {
        /// The entry that removes nothing of its own.
        exclude: CapturePattern,
        /// The entry that already removed it.
        covered_by: CapturePattern,
    },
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
            Self::ExcludeCoveredByExclude {
                exclude,
                covered_by,
            } => write!(
                f,
                "exclude '{exclude}' is already covered by exclude '{covered_by}' and removes nothing further"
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
///
/// `grimoire` is optional too (owner, 2026-12-05). A binding without one is
/// *untracked*: it only says that this alias names this file. Its runs are
/// unlinked, and nothing creates its history implicitly. `giwri ritual track`
/// starts the history and reports the Grimoire to add. A shipped example or a
/// new project has no history store, so a mandatory Grimoire could not be
/// satisfied there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RitualBinding {
    /// The tracked document's project-root-relative path.
    pub path: LogicalPath,
    /// The authoritative Grimoire this alias consumes, or `None` for an
    /// untracked binding.
    pub grimoire: Option<RecordId>,
    /// The Bloodline ordinary operations select through, when the project
    /// maintains one.
    pub default_bloodline: Option<RecordId>,
    /// Which other bound alias fills each Alcove of the bound parent, by
    /// Alcove. Empty for a Ritual that declares no Alcoves. A fill is a
    /// binding, never a definition: a run pins the texts it resolved to, not
    /// these aliases.
    pub fill: BTreeMap<Name, String>,
}

impl RitualBinding {
    fn parse(value: &ValueReader<'_>) -> Result<ParsedBinding> {
        let mut reader = value.table()?;
        let declared = reader.required(ritual_binding::PATH)?;
        let path = declared.logical_path()?;
        // A tracked document beneath an engine-reserved directory is one no
        // Capture could ever preserve, so the binding is refused here rather
        // than accepted and then silently skipped everywhere it is read. The
        // rule is the scope vocabulary's; this only meets it.
        let scope = tracked_scope(&path)
            .map_err(|error| declared.error(DefinitionErrorKind::InvalidCapturePattern(error)))?;
        let grimoire = reader
            .optional(ritual_binding::GRIMOIRE)
            .map(|entry| entry.record_reference(RecordKind::Grimoire))
            .transpose()?;
        let default_bloodline = match reader.optional(ritual_binding::DEFAULT_BLOODLINE) {
            // A Bloodline is a continuation through one Grimoire, so it is
            // meaningless on a binding that names none.
            Some(entry) if grimoire.is_none() => {
                return Err(entry.error(DefinitionErrorKind::BloodlineWithoutGrimoire));
            }
            entry => entry
                .map(|entry| entry.record_reference(RecordKind::Bloodline))
                .transpose()?,
        };
        let mut fill = BTreeMap::new();
        if let Some(entry) = reader.optional(ritual_binding::FILL) {
            for (alcove, alias) in entry.table()?.entries() {
                let alcove = Name::new(alcove).map_err(|error| {
                    alias.error(DefinitionErrorKind::InvalidFill(format!(
                        "an Alcove is named by a Ritual name: {error}"
                    )))
                })?;
                fill.insert(alcove, alias.string()?.to_owned());
            }
        }
        reader.finish()?;
        Ok(ParsedBinding {
            binding: Self {
                path,
                grimoire,
                default_bloodline,
                fill,
            },
            scope,
        })
    }
}

/// A binding and the already validated Capture scope it names while parsing.
struct ParsedBinding {
    binding: RitualBinding,
    scope: CapturePattern,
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
    /// The authored Capture grant. Required: a manifest that states none is
    /// refused rather than defaulted.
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
            None => {
                return Err(DefinitionError::new(
                    "",
                    DefinitionErrorKind::CaptureIncludeRequired,
                ));
            }
        };
        let bindings = match reader.optional(ritual_binding::TABLE) {
            Some(entry) => read_bindings(&entry)?,
            None => BTreeMap::new(),
        };
        reader.finish()?;
        // The reserved set is resolved once both halves that produce it are
        // read, and an `exclude` that reaches any of it is refused before the
        // configuration exists. That is what makes the always-captured rule an
        // invariant rather than an exception: every authored `exclude` a
        // parsed configuration carries has the effect it reads as having.
        let reserved = ReservedPaths::resolve();
        for (index, exclude) in capture.exclude.iter().enumerate() {
            if let Some(reached) = reserved
                .paths()
                .iter()
                .find(|path| capture_containment(exclude, path).is_some())
            {
                return Err(DefinitionError::new(
                    format!("{}.{}[{index}]", capture::TABLE, capture::EXCLUDE),
                    DefinitionErrorKind::ExcludeCoversReserved {
                        exclude: exclude.to_authored(),
                        reserved: reached.to_authored(),
                    },
                ));
            }
        }
        for (alias, parsed) in &bindings {
            let binding = &parsed.binding;
            // Do not let the manifest's implicit reservation satisfy this
            // authorization check: the binding itself is ordinary authored
            // content and must be covered by `include` after excludes.
            if disposition(&capture, &ReservedPaths::empty(), &parsed.scope)
                != NodeDisposition::Included
            {
                return Err(DefinitionError::new(
                    format!(
                        "{}.{}.{}",
                        ritual_binding::TABLE,
                        alias,
                        ritual_binding::PATH
                    ),
                    DefinitionErrorKind::CaptureBindingOutsideGrant {
                        path: binding.path.as_str().to_owned(),
                    },
                ));
            }
        }
        let rituals = bindings
            .into_iter()
            .map(|(alias, parsed)| (alias, parsed.binding))
            .collect();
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
fn read_bindings(value: &ValueReader<'_>) -> Result<BTreeMap<String, ParsedBinding>> {
    let table = value.table()?;
    let mut bindings: BTreeMap<String, ParsedBinding> = BTreeMap::new();
    for (alias, entry) in table.entries() {
        let parsed = RitualBinding::parse(&entry)?;
        if let Some((claimed, _)) = bindings
            .iter()
            .find(|(_, held)| held.binding.path == parsed.binding.path)
        {
            return Err(entry.error(DefinitionErrorKind::DuplicateTrackedPath {
                path: parsed.binding.path.as_str().to_owned(),
                claimed: claimed.clone(),
            }));
        }
        bindings.insert(alias.to_owned(), parsed);
    }
    // What a fill names is local to this file: another bound alias. Whether
    // the parent declares that Alcove, and whether the alias fills it, is the
    // composer's to say, against the Ritual texts.
    for (alias, parsed) in &bindings {
        for (alcove, filler) in &parsed.binding.fill {
            let refusal = if filler == alias {
                Some("an Alcove cannot be filled by the Ritual that declares it")
            } else if !bindings.contains_key(filler) {
                Some("it names no alias bound in this file")
            } else {
                None
            };
            if let Some(refusal) = refusal {
                return Err(DefinitionError::new(
                    format!(
                        "{}.{alias}.{}.{alcove}",
                        value.location(),
                        ritual_binding::FILL
                    ),
                    DefinitionErrorKind::InvalidFill(format!("'{filler}': {refusal}")),
                ));
            }
        }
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
    const EXAMPLE: &str = r#"giwri_schema = "0.6.0"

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

    /// A `giwri.toml` declaring `capture` as `capture` spells it.
    fn manifest(capture: &str) -> String {
        format!(
            "giwri_schema = \"{SCHEMA_VERSION}\"\n[project]\nid = {FIXTURE_PROJECT_VALUE}\nname = \"p\"\n{capture}"
        )
    }

    /// The allowlist law: the grant is what `include` states, so a manifest
    /// that states none grants nothing and is refused rather than quietly
    /// admitting the whole root. `include = []` stays the spelling for
    /// "capture nothing", which is why the refusal names it.
    #[test]
    fn a_manifest_that_declares_no_include_is_refused() {
        let omitted =
            ProjectConfig::parse(&manifest("")).expect_err("an omitted [capture] grants nothing");
        assert_eq!(omitted.location(), "");
        assert_eq!(omitted.kind(), &DefinitionErrorKind::CaptureIncludeRequired);
        let message = omitted.kind().to_string();
        assert!(message.contains("include"), "{message}");
        assert!(message.contains("include = []"), "{message}");

        let declared = ProjectConfig::parse(&manifest("[capture]\nexclude = [\"target/\"]\n"))
            .expect_err("a [capture] table without include grants nothing either");
        assert_eq!(declared.location(), "capture");
        assert_eq!(
            declared.kind(),
            &DefinitionErrorKind::CaptureIncludeRequired
        );

        let empty = ProjectConfig::parse(&manifest("[capture]\ninclude = []\n"))
            .expect("an explicitly empty Capture is a boundary, not an omission");
        assert_eq!(
            empty.capture.include,
            [] as [crate::scope::CapturePattern; 0]
        );
        assert_eq!(
            empty.capture.exclude,
            [] as [crate::scope::CapturePattern; 0]
        );
    }

    /// The refusal is the last thing `Capture::parse` does, so a manifest with
    /// a second defect reports the more specific one first — the ordering
    /// every other `parse` in this file already has.
    #[test]
    fn the_missing_include_refusal_runs_after_every_more_specific_one() {
        let reserved = ProjectConfig::parse(&manifest("[capture]\nexclude = [\".giwri\"]\n"))
            .expect_err("an engine-reserved entry is refused by its own name");
        assert_eq!(
            reserved.kind(),
            &DefinitionErrorKind::InvalidCapturePattern(CapturePatternError::EngineReserved(
                ".giwri"
            ))
        );

        let unknown = ProjectConfig::parse(&manifest("[capture]\nignore = [\"x\"]\n"))
            .expect_err("the authored surface is closed");
        assert_eq!(
            unknown.kind(),
            &DefinitionErrorKind::UnknownKey("ignore".to_owned())
        );
    }

    /// `unmapped` is a policy key with a closed pair of spellings and a
    /// documented default. The grammar is complete in one bump; the CLI and
    /// engine tests cover the policy's admission and status behavior.
    #[test]
    fn the_unmapped_policy_defaults_to_warn_and_admits_exactly_two_spellings() {
        let absent = ProjectConfig::parse(&manifest("[capture]\ninclude = []\n")).unwrap();
        assert_eq!(absent.capture.unmapped, UnmappedPolicy::Warn);

        for (spelling, expected) in [
            ("warn", UnmappedPolicy::Warn),
            ("refuse", UnmappedPolicy::Refuse),
        ] {
            let config = ProjectConfig::parse(&manifest(&format!(
                "[capture]\ninclude = []\nunmapped = \"{spelling}\"\n"
            )))
            .expect("a declared policy parses");
            assert_eq!(config.capture.unmapped, expected);
        }

        let error = ProjectConfig::parse(&manifest(
            "[capture]\ninclude = []\nunmapped = \"ignore\"\n",
        ))
        .expect_err("the pair is closed");
        assert_eq!(error.location(), "capture.unmapped");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnknownValue {
                value: "ignore".to_owned(),
                expected: "\"warn\", \"refuse\"",
            }
        );
    }

    /// A grant `exclude` that reaches the fixed project-reserved manifest does
    /// not parse. Ritual bindings are not reserved; their effective grant
    /// coverage is checked separately at each binding's `path` key.
    #[test]
    fn an_exclude_that_reaches_a_project_reserved_path_is_refused() {
        for entry in ["giwri.toml", "giwri.toml/child"] {
            let error = ProjectConfig::parse(&manifest(&format!(
                "[capture]\ninclude = [\"src/\"]\nexclude = [\"{entry}\"]\n"
            )))
            .expect_err("an exclude that reaches the reserved manifest does not parse");
            assert_eq!(error.location(), "capture.exclude[0]");
            assert_eq!(
                error.kind(),
                &DefinitionErrorKind::ExcludeCoversReserved {
                    exclude: entry.to_owned(),
                    reserved: "giwri.toml".to_owned(),
                }
            );
            let message = error.kind().to_string();
            assert!(message.contains(entry), "{message}");
            assert!(message.contains("giwri.toml"), "{message}");
        }

        // Bound Ritual paths are ordinary grant paths, so including a bound
        // document and narrowing an unrelated subtree parses normally.
        let bindings = format!(
            "[{}.ci]\npath = \"rituals/ci.toml\"\ngrimoire = {GRIMOIRE_PLACEHOLDER}\n",
            ritual_binding::TABLE
        );
        let fine = ProjectConfig::parse(&manifest(&format!(
            "[capture]\ninclude = [\"src/\", \"rituals/ci.toml\"]\nexclude = [\"src/generated/\"]\n{bindings}"
        )))
        .expect("an authorized binding and unrelated exclude parse");
        assert_eq!(fine.capture.exclude, vec![pattern("src/generated/")]);
    }

    /// A tracked Ritual path participates only when the effective project
    /// grant includes it; an include later removed by `exclude` is not enough.
    #[test]
    fn a_binding_must_be_covered_by_the_effective_capture_grant() {
        let binding =
            format!("[ritual.ci]\npath = \"rituals/ci.toml\"\ngrimoire = {GRIMOIRE_PLACEHOLDER}\n");
        let outside = ProjectConfig::parse(&manifest(&format!(
            "[capture]\ninclude = [\"src/\"]\n{binding}"
        )))
        .expect_err("a binding cannot widen the grant");
        assert_eq!(outside.location(), "ritual.ci.path");
        assert_eq!(
            outside.kind(),
            &DefinitionErrorKind::CaptureBindingOutsideGrant {
                path: "rituals/ci.toml".to_owned(),
            }
        );

        let reserved_does_not_grant = ProjectConfig::parse(&manifest(
            "[capture]\ninclude = [\"src/\"]\n[ritual.manifest]\npath = \"giwri.toml\"\ngrimoire = \"grimoire:01890000-0000-7000-8000-000000000000\"\n",
        ))
        .expect_err("the manifest reservation is not a Ritual binding grant");
        assert_eq!(reserved_does_not_grant.location(), "ritual.manifest.path");
        assert!(matches!(
            reserved_does_not_grant.kind(),
            DefinitionErrorKind::CaptureBindingOutsideGrant { .. }
        ));

        let excluded = ProjectConfig::parse(&manifest(&format!(
            "[capture]\ninclude = [\"rituals/\"]\nexclude = [\"rituals/ci.toml\"]\n{binding}"
        )))
        .expect_err("an excluded binding is not authorized by the effective grant");
        assert_eq!(excluded.location(), "ritual.ci.path");
        assert!(matches!(
            excluded.kind(),
            DefinitionErrorKind::CaptureBindingOutsideGrant { .. }
        ));

        let included = ProjectConfig::parse(&manifest(&format!(
            "[capture]\ninclude = [\"rituals/\"]\n{binding}"
        )))
        .expect("a parent include explicitly authorizes the binding");
        assert_eq!(included.rituals["ci"].path.as_str(), "rituals/ci.toml");
    }

    /// An `include = []` grant is a complete statement, and an exclude beside
    /// it is inert rather than refused.
    #[test]
    fn an_empty_grant_admits_an_exclude_and_authorizes_no_selection() {
        let config = ProjectConfig::parse(&manifest(
            "[capture]\ninclude = []\nexclude = [\"target/\"]\n",
        ))
        .expect("an exclude beside an empty grant parses");
        assert_eq!(
            config.capture.include,
            [] as [crate::scope::CapturePattern; 0]
        );

        let refusal = crate::validate_refinement(
            &config.capture,
            &ReservedPaths::from(&config),
            &pattern("src"),
            &[],
            &[],
        )
        .expect_err("an empty grant authorizes no selection at all");
        assert!(matches!(
            refusal,
            crate::RefinementError::SourceOutsideGrant { .. }
        ));
    }

    /// The retired warning and the kept one have different subjects: an
    /// exclude disjoint from every include is the disposition statement the
    /// reporting slice reads, while an exclude beside an explicitly empty
    /// grant still narrows nothing.
    #[test]
    fn a_disjoint_exclude_no_longer_warns_and_an_empty_grant_still_does() {
        let disjoint = capture(&["src/"], &["target/"]);
        assert!(
            disjoint.useless_narrowing().is_empty(),
            "under the allowlist a disjoint exclude states a disposition"
        );

        let empty = capture(&[], &["target/"]);
        let warnings = empty.useless_narrowing();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].location(), "capture.exclude[0]");
        assert_eq!(
            warnings[0].kind(),
            &CaptureWarningKind::ExcludeRefinesEmptyCapture(pattern("target/"))
        );
        assert_eq!(
            warnings[0].kind().to_string(),
            "exclude 'target/' refines an explicitly empty capture (include = []) and narrows nothing"
        );
    }

    /// One entry answers one thing. Under an empty grant the empty-capture
    /// statement is the entry's one answer, and the covered-by warning is not
    /// also raised — while the same two entries under a real grant are.
    #[test]
    fn the_empty_capture_warning_is_the_only_answer_an_empty_grant_gives() {
        let empty = capture(&[], &["a/", "a/b/"]);
        let warnings = empty.useless_narrowing();
        assert_eq!(warnings.len(), 2);
        for warning in &warnings {
            assert!(matches!(
                warning.kind(),
                CaptureWarningKind::ExcludeRefinesEmptyCapture(_)
            ));
        }

        let granted = capture(&["a/"], &["a/", "a/b/"]);
        let covered: Vec<_> = granted
            .useless_narrowing()
            .into_iter()
            .filter(|warning| {
                matches!(
                    warning.kind(),
                    CaptureWarningKind::ExcludeCoveredByExclude { .. }
                )
            })
            .collect();
        assert_eq!(covered.len(), 1);
        assert_eq!(covered[0].location(), "capture.exclude[1]");
    }

    /// An exclude another exclude already covers narrows nothing the first did
    /// not. The warning is raised at the covered entry, and two spellings of
    /// one node warn once rather than twice naming each other.
    #[test]
    fn an_exclude_covered_by_another_exclude_warns_once_at_the_covered_entry() {
        for (excludes, location, covered, coverer) in [
            (["a/b/", "a/b/c/"], "capture.exclude[1]", "a/b/c/", "a/b/"),
            (["a/b/c/", "a/b/"], "capture.exclude[0]", "a/b/c/", "a/b/"),
            (["a/", "a"], "capture.exclude[1]", "a", "a/"),
        ] {
            let grant = capture(&["a/"], &excludes);
            let warnings: Vec<_> = grant
                .useless_narrowing()
                .into_iter()
                .filter(|warning| {
                    matches!(
                        warning.kind(),
                        CaptureWarningKind::ExcludeCoveredByExclude { .. }
                    )
                })
                .collect();
            assert_eq!(warnings.len(), 1, "{excludes:?}");
            assert_eq!(
                warnings[0],
                CaptureWarning::new(
                    location,
                    CaptureWarningKind::ExcludeCoveredByExclude {
                        exclude: pattern(covered),
                        covered_by: pattern(coverer),
                    }
                ),
                "{excludes:?}"
            );
        }
    }

    /// `include_entirely_excluded` survives the flip verbatim: it is about an
    /// include some exclude empties, which the allowlist does not change.
    #[test]
    fn an_include_some_exclude_empties_still_warns_with_the_same_message() {
        let warnings = capture(&["src/", "README.md"], &["README.md"]).useless_narrowing();
        assert_eq!(
            warnings,
            vec![CaptureWarning::new(
                "capture.include[1]",
                CaptureWarningKind::IncludeEntirelyExcluded {
                    include: pattern("README.md"),
                    exclude: pattern("README.md"),
                }
            )],
            "the exclude has an effect; the include it empties is what has none"
        );
        assert_eq!(
            warnings[0].kind().to_string(),
            "include 'README.md' is entirely excluded by 'README.md' and captures nothing"
        );
    }

    /// A tracked document beneath an engine-reserved first segment could never
    /// be captured, so a manifest that binds one is refused by the same name
    /// rule that stops a boundary entry from spelling it.
    #[test]
    fn a_tracked_document_under_an_engine_reserved_directory_is_refused() {
        for entry in [".giwri/ritual.toml", ".git/ritual.toml"] {
            let error = ProjectConfig::parse(&manifest(&format!(
                "[capture]\ninclude = []\n[{}.x]\npath = \"{entry}\"\ngrimoire = {GRIMOIRE_PLACEHOLDER}\n",
                ritual_binding::TABLE
            )))
            .expect_err("a binding beneath an engine-reserved directory is unusable");
            assert_eq!(error.location(), "ritual.x.path");
            assert!(matches!(
                error.kind(),
                DefinitionErrorKind::InvalidCapturePattern(CapturePatternError::EngineReserved(_))
            ));
        }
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
                    (capture::INCLUDE, "[\"src/\", \"rituals/ci.toml\"]"),
                    (capture::EXCLUDE, "[\"src/generated/\"]"),
                    (capture::UNMAPPED, "\"warn\""),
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
                    (ritual_binding::FILL, "{}"),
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
        assert_eq!(
            config.capture.include,
            vec![pattern("src/"), pattern("rituals/ci.toml")]
        );
        assert_eq!(config.capture.unmapped, UnmappedPolicy::Warn);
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
            "giwri_schema = \"{giwri_schema_version}\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n\n[capture]\ninclude = [\"rituals/ci.toml\", \"rituals/review.toml\", \"r.toml\", \"a.toml\", \"b.toml\"]\n\n{bindings}",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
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
        assert_eq!(binding.grimoire.map(|id| id.to_string()), Some(grimoire));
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
    fn a_binding_requires_the_path_it_names() {
        let grimoire = generated(RecordKind::Grimoire);
        let error = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\ngrimoire = \"{grimoire}\"\n"
        )))
        .unwrap_err();
        assert_eq!(error.location(), "ritual.review.path");
        assert_eq!(error.kind(), &DefinitionErrorKind::MissingKey);
    }

    /// A binding without a Grimoire only names a file: it is *untracked*, and
    /// nothing creates history for it implicitly (owner, 2026-12-05).
    #[test]
    fn an_untracked_binding_names_a_file_and_no_history() {
        let config = ProjectConfig::parse(&bound(
            "[ritual.review]\npath = \"r.toml\"\nfill = { build = \"build\" }\n\n[ritual.build]\npath = \"a.toml\"\n",
        ))
        .unwrap();
        let binding = &config.rituals["review"];
        assert_eq!(binding.path.as_str(), "r.toml");
        assert_eq!(binding.grimoire, None);
        assert_eq!(binding.default_bloodline, None);
        assert_eq!(config.rituals["build"].grimoire, None);
    }

    /// A Bloodline is a continuation through one Grimoire, so naming one
    /// without the Grimoire is refused where it is written.
    #[test]
    fn a_default_bloodline_without_a_grimoire_is_refused_at_its_key() {
        let bloodline = generated(RecordKind::Bloodline);
        let error = ProjectConfig::parse(&bound(&format!(
            "[ritual.review]\npath = \"r.toml\"\ndefault_bloodline = \"{bloodline}\"\n"
        )))
        .unwrap_err();
        assert_eq!(error.location(), "ritual.review.default_bloodline");
        assert_eq!(error.kind(), &DefinitionErrorKind::BloodlineWithoutGrimoire);
        assert!(error.to_string().contains("grimoire"), "{error}");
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
            ProjectConfig::parse(concat!(giwri_grammar::schema_line!(), "ritual = 3\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = []\n"))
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
        // The `0.3.0` row moves the project surface, and it is the surface's
        // second breaking move: `[capture] include` is required, so a manifest
        // accepted before it is refused after it.
        assert_eq!(config.schemas.project.to_string(), "0.3.0");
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
                include: vec![pattern("src/"), pattern("Cargo.toml")],
                exclude: vec![pattern("target/"), pattern("src/generated/")],
                unmapped: UnmappedPolicy::Warn,
            }
        );
        let include = &config.capture.include;
        assert_eq!(include[0].path().as_str(), "src");
        assert_eq!(include[1].path().as_str(), "Cargo.toml");

        let copy = config.clone();
        assert_eq!(copy, config);
        assert!(format!("{config:?}").contains("example-service"));
    }

    fn capture(include: &[&str], exclude: &[&str]) -> Capture {
        Capture {
            include: include.iter().copied().map(pattern).collect(),
            exclude: exclude.iter().copied().map(pattern).collect(),
            unmapped: UnmappedPolicy::Warn,
        }
    }

    #[test]
    fn an_effective_narrowing_is_never_warned_about() {
        assert_eq!(
            capture(&["src/", "Cargo.toml"], &["src/generated/"]).useless_narrowing(),
            [] as [crate::CaptureWarning; 0]
        );
        assert!(
            capture(&["src/"], &[]).useless_narrowing().is_empty(),
            "an empty exclude list has no entry to locate"
        );
        assert!(
            capture(&[], &[]).useless_narrowing().is_empty(),
            "an intentionally empty capture is not itself a warning"
        );
    }

    #[test]
    fn an_exclude_over_an_intentionally_empty_capture_is_warned_about() {
        let warnings = capture(&[], &["target/"]).useless_narrowing();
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
    fn an_include_some_exclude_empties_is_warned_about_at_its_own_index() {
        let swallowed = capture(&["src/lib.rs"], &["src/"]).useless_narrowing();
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

        let equal = capture(&["src/"], &["src/"]).useless_narrowing();
        assert_eq!(
            equal[0].kind(),
            &CaptureWarningKind::IncludeEntirelyExcluded {
                include: pattern("src/"),
                exclude: pattern("src/"),
            },
            "an exclude equal to an include empties it just as completely"
        );

        let alongside =
            capture(&["docs/", "src/lib.rs"], &["docs/keep.md", "src/"]).useless_narrowing();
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
        let warnings = capture(&["src/", "src/vendored/"], &["src/vendored/"]).useless_narrowing();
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
    /// carries, and it is read from the relation rather than decided again.
    #[test]
    fn an_include_two_excludes_both_cover_names_the_first_authored_one() {
        let warnings: Vec<_> = capture(&["src/lib.rs"], &["src/", "src/lib.rs"])
            .useless_narrowing()
            .into_iter()
            .filter(|warning| {
                matches!(
                    warning.kind(),
                    CaptureWarningKind::IncludeEntirelyExcluded { .. }
                )
            })
            .collect();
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
                "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\nexclude = [\"{entry}\"]\n",
                giwri_schema_version = giwri_grammar::SCHEMA_VERSION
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
                "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [{entry}]\n",
                giwri_schema_version = giwri_grammar::SCHEMA_VERSION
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

        let project = ProjectConfig::parse(giwri_grammar::schema_line!())
            .err()
            .unwrap();
        assert_eq!(project.location(), "project");
        assert_eq!(project.kind(), &DefinitionErrorKind::MissingKey);

        // Both required keys are required, and each is missing at its own
        // location: an empty `[project]` names the identity first, and a table
        // that declares only the identity names the label.
        let unidentified =
            ProjectConfig::parse(concat!(giwri_grammar::schema_line!(), "[project]\n"))
                .err()
                .unwrap();
        assert_eq!(unidentified.location(), "project.id");
        assert_eq!(unidentified.kind(), &DefinitionErrorKind::MissingKey);

        let named = ProjectConfig::parse(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"{FIXTURE_PROJECT}\"\n",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
        .err()
        .unwrap();
        assert_eq!(named.location(), "project.name");
        assert_eq!(named.kind(), &DefinitionErrorKind::MissingKey);

        // `owner` stands in for the plausible-looking key nothing declares.
        // The sample used to be `id`, which the surface now admits.
        let extra_project = ProjectConfig::parse(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"{FIXTURE_PROJECT}\"\nname = \"p\"\nowner = 1\n", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
        .err()
        .unwrap();
        assert_eq!(extra_project.location(), "project.owner");
        assert_eq!(
            extra_project.kind(),
            &DefinitionErrorKind::UnknownKey("owner".to_owned())
        );

        let extra_capture = ProjectConfig::parse(concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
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
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = []\n[ritual.summon.build]\ncommand = [\"make\"]\n"
        ))
        .err()
        .unwrap();
        assert_eq!(definition_fragment.location(), "ritual.summon.path");
        assert_eq!(
            definition_fragment.kind(),
            &DefinitionErrorKind::MissingKey,
            "giwri.toml never contains Ritual definitions"
        );
    }

    /// Each configuration table is type-checked where it is declared: a scalar
    /// where a table or array belongs is a located type refusal.
    #[test]
    fn the_configuration_tables_are_type_checked() {
        let mistyped =
            ProjectConfig::parse(concat!(giwri_grammar::schema_line!(), "project = 1\n"))
                .err()
                .unwrap();
        assert_eq!(
            mistyped.kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        let capture_type = ProjectConfig::parse(concat!(
            giwri_grammar::schema_line!(),
            "capture = 1\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n"
        ))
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
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = 1\n"),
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
                "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = {value}\nname = \"p\"\n", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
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
        let mistyped = ProjectConfig::parse(concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = 1\nname = \"p\"\n"
        ))
        .expect_err("an integer is not a project identity");
        assert_eq!(mistyped.location(), "project.id");
    }

    #[test]
    fn the_project_label_must_be_a_string() {
        let error = ProjectConfig::parse(concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = 1\n"
        ))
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

#[cfg(test)]
mod fill_tests;
