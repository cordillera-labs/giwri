//! `giwri.toml`: tracked project configuration.
//!
//! This file is the single authority for Capture boundaries and never
//! contains Ritual definitions. Its include/exclude entries are the binding
//! path-scope algebra — exact file or recursive directory, refined by the
//! narrower scope — not a glob or gitignore pattern language.
//!
//! Capture is preservation-first. If the author omits `[capture]`, or declares
//! `[capture]` without `include`, the effective boundary is the whole mutable
//! project root except engine-reserved paths. An explicit `include = []`
//! instead means "capture no project content". The distinction is preserved in
//! the parsed model so elaboration can apply the safe whole-root default rather
//! than collapsing omission into an empty selection.

use crate::document::{DomainSchemas, SchemaVersion, read_schema_version};
use crate::error::DefinitionError;
use crate::reader::{Result, TableReader, ValueReader, parse_document};
use crate::scope::CapturePattern;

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
    use crate::scope::{CapturePatternError, PathScope};
    use giwri_core::LogicalPathError;

    /// The `giwri.toml` example of `docs/authored-surface-schema.md`.
    const EXAMPLE: &str = r#"giwri_schema = "0.0.1"

[project]
name = "example-service"        # human label; not a GIWRI identity

[capture]
include = [
    "src/",                     # trailing slash: recursive directory scope
    "Cargo.toml",               # no trailing slash: exact file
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
        assert_eq!(include[0].scope(), PathScope::RecursiveDirectory);
        assert_eq!(include[1].scope(), PathScope::File);

        let copy = config.clone();
        assert_eq!(copy, config);
        assert!(format!("{config:?}").contains("example-service"));
    }

    #[test]
    fn omission_and_explicit_empty_capture_are_distinct() {
        let omitted =
            ProjectConfig::parse("giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n").unwrap();
        assert!(omitted.capture.uses_default_whole_root());
        assert!(omitted.capture.exclude.is_empty());

        let capture_without_include = ProjectConfig::parse(
            "giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n[capture]\nexclude = [\"target/\"]\n",
        )
        .unwrap();
        assert!(capture_without_include.capture.uses_default_whole_root());
        assert_eq!(
            capture_without_include.capture.exclude,
            vec![pattern("target/")]
        );

        let empty = ProjectConfig::parse(
            "giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n[capture]\ninclude = []\n",
        )
        .unwrap();
        assert_eq!(empty.capture.include, Some(Vec::new()));
        assert!(empty.capture.exclude.is_empty());
        assert!(!empty.capture.uses_default_whole_root());
    }

    #[test]
    fn the_engine_reserved_directories_are_not_configurable() {
        for entry in [".giwri/", ".git/", ".giwri", ".git/config"] {
            let text = format!(
                "giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n[capture]\nexclude = [\"{entry}\"]\n"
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
                "giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n[capture]\ninclude = [{entry}]\n"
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

        let project = ProjectConfig::parse("giwri_schema = \"0.0.1\"\n")
            .err()
            .unwrap();
        assert_eq!(project.location(), "project");
        assert_eq!(project.kind(), &DefinitionErrorKind::MissingKey);

        let named = ProjectConfig::parse("giwri_schema = \"0.0.1\"\n[project]\n")
            .err()
            .unwrap();
        assert_eq!(named.location(), "project.name");
        assert_eq!(named.kind(), &DefinitionErrorKind::MissingKey);

        let extra_project =
            ProjectConfig::parse("giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\nid = 1\n")
                .err()
                .unwrap();
        assert_eq!(extra_project.location(), "project.id");
        assert_eq!(
            extra_project.kind(),
            &DefinitionErrorKind::UnknownKey("id".to_owned())
        );

        let extra_capture = ProjectConfig::parse(concat!(
            "giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n",
            "[capture]\nignore = [\"x\"]\n"
        ))
        .err()
        .unwrap();
        assert_eq!(
            extra_capture.kind(),
            &DefinitionErrorKind::UnknownKey("ignore".to_owned())
        );

        let rituals = ProjectConfig::parse(
            "giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n[ritual]\nname = \"r\"\n",
        )
        .err()
        .unwrap();
        assert_eq!(
            rituals.kind(),
            &DefinitionErrorKind::UnknownKey("ritual".to_owned()),
            "giwri.toml never contains Ritual definitions"
        );

        let mistyped = ProjectConfig::parse("giwri_schema = \"0.0.1\"\nproject = 1\n")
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
            "giwri_schema = \"0.0.1\"\ncapture = 1\n[project]\nname = \"p\"\n",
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
            "giwri_schema = \"0.0.1\"\n[project]\nname = \"p\"\n[capture]\ninclude = 1\n",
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
        let error = ProjectConfig::parse("giwri_schema = \"0.0.1\"\n[project]\nname = 1\n")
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
