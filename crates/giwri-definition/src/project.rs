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
//! them without failing the parse.

use crate::document::{DomainSchemas, SchemaVersion, read_schema_version};
use crate::error::DefinitionError;
use crate::path_overlap::{Containment, capture_containment};
use crate::reader::{Result, TableReader, ValueReader, parse_document};
use crate::scope::CapturePattern;
use std::fmt;

/// The human project label. It is a description, not a GIWRI identity, so it
/// is not constrained to the authored name vocabulary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub name: String,
}

impl Project {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let name = reader.required("name")?.string()?.to_owned();
        reader.finish()?;
        Ok(Self { name })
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
        let include = read_optional_patterns(&mut reader, "include")?;
        let exclude = read_optional_patterns(&mut reader, "exclude")?.unwrap_or_default();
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
            if let Some(exclude) = swallowing_exclude(&self.exclude, entry) {
                warnings.push(CaptureWarning::new(
                    format!("capture.include[{index}]"),
                    CaptureWarningKind::IncludeEntirelyExcluded {
                        include: entry.clone(),
                        exclude: exclude.clone(),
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

/// The first exclude entry that empties `include` rather than refining it, or
/// `None` when the include still captures something.
fn swallowing_exclude<'a>(
    exclude: &'a [CapturePattern],
    include: &CapturePattern,
) -> Option<&'a CapturePattern> {
    exclude.iter().find(|entry| {
        matches!(
            capture_containment(entry, include),
            Some(Containment::Equal | Containment::Contains)
        )
    })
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
        let document = parse_document("giwri.toml", text)?;
        let mut reader = TableReader::new("", &document);
        let (schema_version, schemas) = read_schema_version(&reader.required("giwri_schema")?)?;
        let project = Project::parse(&reader.required("project")?)?;
        let capture = match reader.optional("capture") {
            Some(entry) => Capture::parse(&entry)?,
            None => Capture::default(),
        };
        reader.finish()?;
        Ok(Self {
            schema_version,
            schemas,
            project,
            capture,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SCHEMA_VERSION;
    use crate::error::DefinitionErrorKind;
    use crate::scope::CapturePatternError;
    use giwri_core::LogicalPathError;

    /// The `giwri.toml` example of `docs/authored-surface-schema.md`.
    const EXAMPLE: &str = r#"giwri_schema = "0.1.0"

[project]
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

    fn pattern(value: &str) -> CapturePattern {
        CapturePattern::new(value).unwrap()
    }

    #[test]
    fn the_documented_project_configuration_parses() {
        let config = ProjectConfig::parse(EXAMPLE).unwrap();
        assert_eq!(config.schema_version.to_string(), SCHEMA_VERSION);
        // The `0.1.0` row moves the project surface ahead of the binding
        // fields a later slice adds. Nothing in this surface changed yet, so
        // the documented configuration must still parse unaltered under the
        // new version — the row moving is not itself a shape change.
        assert_eq!(config.schemas.project.to_string(), "0.1.0");
        assert_eq!(
            config.project,
            Project {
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
            ProjectConfig::parse("giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n").unwrap();
        assert!(omitted.capture.uses_default_whole_root());
        assert!(omitted.capture.exclude.is_empty());

        let capture_without_include = ProjectConfig::parse(
            "giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n[capture]\nexclude = [\"target/\"]\n",
        )
        .unwrap();
        assert!(capture_without_include.capture.uses_default_whole_root());
        assert_eq!(
            capture_without_include.capture.exclude,
            vec![pattern("target/")]
        );

        let empty = ProjectConfig::parse(
            "giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n[capture]\ninclude = []\n",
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

    #[test]
    fn the_engine_reserved_directories_are_not_configurable() {
        for entry in [".giwri/", ".git/", ".giwri", ".git/config"] {
            let text = format!(
                "giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n[capture]\nexclude = [\"{entry}\"]\n"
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
                "giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n[capture]\ninclude = [{entry}]\n"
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

        let unversioned = ProjectConfig::parse("[project]\nname = \"p\"\n")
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

        let project = ProjectConfig::parse("giwri_schema = \"0.1.0\"\n")
            .err()
            .unwrap();
        assert_eq!(project.location(), "project");
        assert_eq!(project.kind(), &DefinitionErrorKind::MissingKey);

        let named = ProjectConfig::parse("giwri_schema = \"0.1.0\"\n[project]\n")
            .err()
            .unwrap();
        assert_eq!(named.location(), "project.name");
        assert_eq!(named.kind(), &DefinitionErrorKind::MissingKey);

        let extra_project =
            ProjectConfig::parse("giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\nid = 1\n")
                .err()
                .unwrap();
        assert_eq!(extra_project.location(), "project.id");
        assert_eq!(
            extra_project.kind(),
            &DefinitionErrorKind::UnknownKey("id".to_owned())
        );

        let extra_capture = ProjectConfig::parse(concat!(
            "giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n",
            "[capture]\nignore = [\"x\"]\n"
        ))
        .err()
        .unwrap();
        assert_eq!(
            extra_capture.kind(),
            &DefinitionErrorKind::UnknownKey("ignore".to_owned())
        );

        let rituals = ProjectConfig::parse(
            "giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n[ritual]\nname = \"r\"\n",
        )
        .err()
        .unwrap();
        assert_eq!(
            rituals.kind(),
            &DefinitionErrorKind::UnknownKey("ritual".to_owned()),
            "giwri.toml never contains Ritual definitions"
        );

        let mistyped = ProjectConfig::parse("giwri_schema = \"0.1.0\"\nproject = 1\n")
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
            "giwri_schema = \"0.1.0\"\ncapture = 1\n[project]\nname = \"p\"\n",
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
            "giwri_schema = \"0.1.0\"\n[project]\nname = \"p\"\n[capture]\ninclude = 1\n",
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

    #[test]
    fn the_project_label_must_be_a_string() {
        let error = ProjectConfig::parse("giwri_schema = \"0.1.0\"\n[project]\nname = 1\n")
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
