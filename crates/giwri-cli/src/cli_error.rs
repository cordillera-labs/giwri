//! Located rejections the `giwri` binary itself detects, beyond what
//! `giwri-grammar` already rejects while parsing and validating.
//!
//! Every variant here follows the same house style as
//! [`giwri_grammar::DefinitionError`] and [`giwri_ritual::ConsumerRefusal`]:
//! a located message naming the authored or invoked construct that failed,
//! never a byte offset.

use crate::exec_error::ExecError;
use giwri_domain::{LogicalPathError, OperationMessageError, RecordIdError};
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_grammar::{DefinitionError, NameError};
use giwri_lore::LoreError;
use giwri_ritual::{ConsumerRefusal, IdentityError, NormalizationError};
use std::fmt;

/// What the CLI itself rejected: an argument shape it cannot resolve to one
/// file, a `why` question naming something the graph does not declare, or a
/// `ritual` argument that cannot be resolved before the store is ever
/// touched.
#[derive(Debug, Clone, PartialEq)]
pub enum CliErrorKind {
    /// Both the file positional and `--file` were given.
    ConflictingFileArguments,
    /// Neither the file positional nor `--file` was given.
    MissingFileArgument,
    /// The named file could not be read from disk.
    UnreadableFile(String),
    /// `--json` of a composed definition's static or overlay document: keyed
    /// by the parent's definition alone, it cannot name a composition yet.
    ComposedStaticDocument,
    /// `graph <definition-text>` of a text that declares Alcoves: what it
    /// composes to depends on the fills a run pinned.
    ComposedDefinitionText,
    /// An OS-level process argument is not valid UTF-8.
    NonUtf8Argument,
    /// `ritual --project`: the named project root is not an existing
    /// directory. Creating a store beneath a path that is not there yet would
    /// silently found a project's whole definition history in the wrong place.
    ProjectRootMissing,
    /// `init`: the project root exists but could not be listed, so the
    /// `[capture]` block init derives from it cannot be derived at all. The
    /// operating system's own words travel with it, because the operator's
    /// next action depends on *why* — a permission, a vanished directory, a
    /// filesystem that went away.
    ProjectRootUnreadable(String),
    /// `ritual`: the named document does not sit beneath the project root, so
    /// it has no project-relative path to track it under.
    PathOutsideProject,
    /// `ritual`: the document's path, once made project-relative, is not a
    /// portable tracked path.
    MalformedTrackedPath(LogicalPathError),
    /// `ritual record --expect-head`: the given value does not name a
    /// `RitualRevision`.
    MalformedRevisionId(RecordIdError),
    /// `why <history-entity>`: the supplied identity is not a valid typed
    /// record id.
    MalformedHistoryId {
        entity: String,
        source: RecordIdError,
    },
    /// `ritual track --name` / `ritual import --name`: the given value is not
    /// a valid authored name.
    InvalidRitualName(NameError),
    /// `ritual --note`: the given value cannot be preserved as the
    /// operation's explanatory message.
    InvalidProvenanceNote(OperationMessageError),
    /// `init`: a `giwri.toml` already exists at the project root. This
    /// command initializes; it never overwrites an existing configuration.
    ProjectAlreadyInitialized,
    /// `init`: the starter configuration could not be written.
    UnwritableProjectConfiguration(String),
    /// `--project`: the named directory exists but holds no `giwri.toml`.
    /// An explicit root is verified, never reinterpreted; nothing operates on
    /// a project that was never established.
    ProjectNotInitialized,
    /// No `--project` was given and no ancestor of the working directory is
    /// an initialized project root.
    NoEnclosingProject,
    /// The machine-local configuration file exists but this binary cannot read
    /// it: it is not TOML, does not declare the schema it is written against,
    /// carries a key this binary does not read, or states a value the closed
    /// vocabulary does not admit. Located at the file itself, because the
    /// operator's next action is to edit it.
    MalformedLocalConfig(String),
    /// `report --latest`: the project has no recorded run, so there is none to
    /// report. Nothing is created to answer it.
    NoRecordedRun,
    /// `show`: its arguments do not name what it needs, and the command that
    /// would. Clap cannot say this: whether the first name is a run or a step
    /// depends on `--latest`.
    ShowArguments(String),
}

impl fmt::Display for CliErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConflictingFileArguments => {
                f.write_str("the Ritual document was named both positionally and with --file")
            }
            Self::MissingFileArgument => {
                f.write_str("no Ritual document was named; pass it positionally or with --file")
            }
            Self::UnreadableFile(message) => write!(f, "could not read the file: {message}"),
            Self::ComposedStaticDocument => write!(
                f,
                "a composed definition has no JSON topology document yet: the document is keyed by \
                 the parent's definition alone, which two fills would compose differently; use the \
                 text view, until the composition-aware documents of \
                 agent-plans/2026-12-05-alcove-graph-why-origin.md"
            ),
            Self::ComposedDefinitionText => write!(
                f,
                "this definition text declares Alcoves, so what it composes to depends on the \
                 fills a run pinned; name the run's GraphInstance instead: giwri graph <graph-instance>"
            ),
            Self::NonUtf8Argument => f.write_str("the argument is not valid UTF-8"),
            Self::ProjectRootMissing => {
                f.write_str("the project root is not an existing directory")
            }
            Self::ProjectRootUnreadable(source) => write!(
                f,
                "the project root could not be listed, so no [capture] block could be derived: {source}"
            ),
            Self::PathOutsideProject => {
                f.write_str("the document is outside the project root and cannot be tracked there")
            }
            Self::MalformedTrackedPath(error) => {
                write!(
                    f,
                    "the document's project-relative path is invalid: {error}"
                )
            }
            Self::MalformedRevisionId(error) => {
                write!(f, "'--expect-head' does not name a RitualRevision: {error}")
            }
            Self::MalformedHistoryId { entity, source } => {
                write!(
                    f,
                    "'{entity}' does not name a typed history record: {source}"
                )
            }
            Self::InvalidRitualName(error) => {
                write!(f, "'--name' is not a valid Ritual name: {error}")
            }
            Self::InvalidProvenanceNote(error) => {
                write!(f, "'--note' cannot be preserved: {error}")
            }
            Self::ProjectAlreadyInitialized => write!(
                f,
                "a {PROJECT_MANIFEST} already exists here; \
                 init never overwrites an existing configuration"
            ),
            Self::UnwritableProjectConfiguration(message) => {
                write!(
                    f,
                    "the starter configuration could not be written: {message}"
                )
            }
            Self::ProjectNotInitialized => write!(
                f,
                "this directory is not an initialized project root (no {PROJECT_MANIFEST}); \
                 establish one with `giwri init`"
            ),
            Self::NoEnclosingProject => f.write_str(
                "no initialized project here or in any enclosing directory; \
                 establish one with `giwri init`, or name one with --project",
            ),
            Self::NoRecordedRun => f.write_str(
                "the project has no recorded run to report; start one with `giwri invoke <ritual>`",
            ),
            Self::ShowArguments(message) => f.write_str(message),
            Self::MalformedLocalConfig(message) => write!(
                f,
                "this machine-local configuration cannot be read: {message}"
            ),
        }
    }
}

/// A rejection of an invocation, located at the CLI argument or `why`
/// question construct that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct CliError {
    location: String,
    kind: CliErrorKind,
}

impl CliError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: CliErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &CliErrorKind {
        &self.kind
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for CliError {}

/// A refusal of a composed definition, and the file it is located in: a
/// fill's bound path, `giwri.toml`, or a pinned fill text. A refusal in the
/// root document names no file, exactly as a plain document's refusal does.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposedError {
    file: Option<String>,
    /// Boxed: every command's error is a `GiwriError`, and a refusal carries
    /// a whole nested refusal of its own.
    refusal: Box<giwri_ritual::CompositionRefusal>,
}

impl ComposedError {
    /// The file the refusal is located in, when it is not the root document.
    #[must_use]
    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    /// The composer's refusal.
    #[must_use]
    pub const fn refusal(&self) -> &giwri_ritual::CompositionRefusal {
        &self.refusal
    }
}

impl fmt::Display for ComposedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{file}: ")?;
        }
        write!(f, "{}", self.refusal)
    }
}

impl GiwriError {
    /// A composer refusal, with `file` naming where a non-root component's
    /// text lives. A refusal of the root's own parse, identity or validation
    /// is reported exactly as a plain document's is.
    #[must_use]
    pub fn composed(refusal: giwri_ritual::CompositionRefusal, file: Option<String>) -> Self {
        use giwri_ritual::{Component, CompositionError};
        match (refusal.component(), refusal.error()) {
            (Component::Root, CompositionError::Definition(error)) => {
                Self::Definition(error.clone())
            }
            (Component::Root, CompositionError::Normalization(error)) => {
                Self::Normalization(error.clone())
            }
            (Component::Root, CompositionError::Admission(error)) => Self::Admission(error.clone()),
            (Component::Root, CompositionError::Composition { .. }) => {
                Self::Composition(ComposedError {
                    file: None,
                    refusal: Box::new(refusal),
                })
            }
            _ => Self::Composition(ComposedError {
                file,
                refusal: Box::new(refusal),
            }),
        }
    }

    /// The file a composed refusal is located in, when that is not the root
    /// document.
    #[must_use]
    pub fn file(&self) -> Option<&str> {
        match self {
            Self::Composition(error) => error.file(),
            _ => None,
        }
    }
}

/// Every located rejection this binary can report, whichever layer detected
/// it: reading the file, parsing the document, validating its graph,
/// resolving a `why` question against the validated graph, or the
/// definition-revision store rejecting a `ritual` operation.
#[derive(Debug, Clone, PartialEq)]
pub enum GiwriError {
    /// A composition refusal, located in the file whose text is wrong.
    Composition(ComposedError),
    Definition(DefinitionError),
    /// A consumer-declared Ritual broke a validation rule.
    Admission(ConsumerRefusal),
    Normalization(NormalizationError),
    Cli(CliError),
    Lore(LoreError),
    Exec(ExecError),
}

impl GiwriError {
    /// The authored key path, CLI argument, store path, or construct name
    /// that failed.
    #[must_use]
    pub fn location(&self) -> &str {
        match self {
            Self::Composition(error) => error.refusal.location(),
            Self::Definition(error) => error.location(),
            Self::Admission(error) => error.location(),
            Self::Normalization(error) => error.location(),
            Self::Cli(error) => error.location(),
            Self::Lore(error) => error.location(),
            Self::Exec(error) => error.location(),
        }
    }
}

impl fmt::Display for GiwriError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Composition(error) => write!(f, "{error}"),
            Self::Definition(error) => write!(f, "{error}"),
            Self::Admission(error) => write!(f, "{error}"),
            Self::Normalization(error) => write!(f, "{error}"),
            Self::Cli(error) => write!(f, "{error}"),
            Self::Lore(error) => write!(f, "{error}"),
            Self::Exec(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for GiwriError {}

impl From<DefinitionError> for GiwriError {
    fn from(error: DefinitionError) -> Self {
        Self::Definition(error)
    }
}

impl From<LoreError> for GiwriError {
    fn from(error: LoreError) -> Self {
        Self::Lore(error)
    }
}

/// Computing a document's identity parses it first, so its rejection is
/// already one of two layers this enum names.
impl From<IdentityError> for GiwriError {
    fn from(error: IdentityError) -> Self {
        match error {
            IdentityError::Definition(error) => Self::Definition(error),
            IdentityError::Normalization(error) => Self::Normalization(error),
        }
    }
}

impl From<CliError> for GiwriError {
    fn from(error: CliError) -> Self {
        Self::Cli(error)
    }
}

impl From<ExecError> for GiwriError {
    fn from(error: ExecError) -> Self {
        Self::Exec(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr as _;

    fn malformed_path() -> LogicalPathError {
        giwri_domain::LogicalPath::new("/absolute").expect_err("rejects an absolute path")
    }

    fn malformed_revision_id() -> RecordIdError {
        giwri_domain::RecordId::from_str("not-an-identity")
            .expect_err("rejects a value that is not a record identity")
    }

    fn malformed_name() -> NameError {
        NameError::Empty
    }

    fn malformed_note() -> OperationMessageError {
        giwri_domain::OperationMessage::new("").expect_err("rejects an empty message")
    }

    /// A `NormalizationError` has no public constructor, so tests reach one
    /// the same way production code does: a metadata value with no canonical
    /// JSON form, rejected while its document's identity is computed.
    fn normalization_error() -> GiwriError {
        let text = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n",
        );
        giwri_ritual::DocumentIdentity::compute(text)
            .unwrap_err()
            .into()
    }

    /// A composition refusal: the root's own parse, identity and
    /// validation refusals are reported exactly as a plain document's; any
    /// other carries the file its component lives in.
    #[test]
    fn a_composed_refusal_is_reported_by_its_component() {
        use giwri_ritual::{Component, Composition, CompositionCode, CompositionRefusal};
        let refused = |root: &str| {
            Composition::compose(root, &std::collections::BTreeMap::default()).unwrap_err()
        };
        let plain = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
        );
        let unparsable = GiwriError::composed(refused("not toml ="), Some("f".to_owned()));
        assert!(matches!(unparsable, GiwriError::Definition(_)));
        assert_eq!(unparsable.file(), None);
        let invalid = refused(&plain.replace("entries = [\"only\"]", "entries = [\"x\"]"));
        assert!(matches!(
            GiwriError::composed(invalid, None),
            GiwriError::Admission(_)
        ));
        let identity = refused(&format!(
            "{plain}[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n"
        ));
        assert!(matches!(
            GiwriError::composed(identity, None),
            GiwriError::Normalization(_)
        ));
        let root = CompositionRefusal::new(
            Component::Root,
            CompositionCode::MissingFill,
            "ritual.alcove.build",
            "no fill",
        );
        let reported = GiwriError::composed(root, Some("ignored".to_owned()));
        assert_eq!(reported.file(), None);
        assert_eq!(reported.location(), "ritual.alcove.build");
        assert_eq!(reported.to_string(), "ritual.alcove.build: no fill");
        let fill = CompositionRefusal::new(
            Component::Fill(giwri_grammar::Name::new("build").unwrap()),
            CompositionCode::InvalidContract,
            "ritual.contract.result",
            "no result",
        );
        let reported = GiwriError::composed(fill, Some("rituals/build.ritual.toml".to_owned()));
        assert_eq!(reported.file(), Some("rituals/build.ritual.toml"));
        assert_eq!(
            reported.to_string(),
            "rituals/build.ritual.toml: ritual.contract.result: no result"
        );
        let build = Component::Fill(giwri_grammar::Name::new("build").unwrap());
        assert!(
            matches!(&reported, GiwriError::Composition(composed) if composed.refusal().component() == &build)
        );
        let unparsable: GiwriError = giwri_ritual::DocumentIdentity::compute("not toml =")
            .unwrap_err()
            .into();
        assert!(matches!(unparsable, GiwriError::Definition(_)));
    }

    #[test]
    fn cli_errors_render_their_location_and_kind() {
        let error = CliError::new("file", CliErrorKind::UnreadableFile("gone".to_owned()));
        assert_eq!(error.location(), "file");
        assert_eq!(
            error.kind(),
            &CliErrorKind::UnreadableFile("gone".to_owned())
        );
        assert!(error.to_string().starts_with("file: "), "{error}");
    }

    #[test]
    fn every_cli_error_kind_has_a_stable_message() {
        let cases: Vec<(CliErrorKind, String)> = vec![
            (
                CliErrorKind::ConflictingFileArguments,
                "the Ritual document was named both positionally and with --file".to_owned(),
            ),
            (
                CliErrorKind::MissingFileArgument,
                "no Ritual document was named; pass it positionally or with --file".to_owned(),
            ),
            (
                CliErrorKind::ComposedStaticDocument,
                CliErrorKind::ComposedStaticDocument.to_string(),
            ),
            (
                CliErrorKind::ComposedDefinitionText,
                CliErrorKind::ComposedDefinitionText.to_string(),
            ),
            (
                CliErrorKind::UnreadableFile("not found".to_owned()),
                "could not read the file: not found".to_owned(),
            ),
            (
                CliErrorKind::NonUtf8Argument,
                "the argument is not valid UTF-8".to_owned(),
            ),
            (
                CliErrorKind::ProjectRootMissing,
                "the project root is not an existing directory".to_owned(),
            ),
            (
                CliErrorKind::ProjectRootUnreadable("permission denied".to_owned()),
                concat!(
                    "the project root could not be listed, so no [capture] block could be ",
                    "derived: permission denied"
                )
                .to_owned(),
            ),
            (
                CliErrorKind::PathOutsideProject,
                "the document is outside the project root and cannot be tracked there".to_owned(),
            ),
            (
                CliErrorKind::MalformedTrackedPath(malformed_path()),
                format!(
                    "the document's project-relative path is invalid: {}",
                    malformed_path()
                ),
            ),
            (
                CliErrorKind::MalformedRevisionId(malformed_revision_id()),
                format!(
                    "'--expect-head' does not name a RitualRevision: {}",
                    malformed_revision_id()
                ),
            ),
            (
                CliErrorKind::InvalidRitualName(malformed_name()),
                format!("'--name' is not a valid Ritual name: {}", malformed_name()),
            ),
            (
                CliErrorKind::InvalidProvenanceNote(malformed_note()),
                format!("'--note' cannot be preserved: {}", malformed_note()),
            ),
            (
                CliErrorKind::ProjectAlreadyInitialized,
                "a giwri.toml already exists here; init never overwrites an existing \
                 configuration"
                    .to_owned(),
            ),
            (
                CliErrorKind::UnwritableProjectConfiguration("denied".to_owned()),
                "the starter configuration could not be written: denied".to_owned(),
            ),
            (
                CliErrorKind::ProjectNotInitialized,
                "this directory is not an initialized project root (no giwri.toml); \
                 establish one with `giwri init`"
                    .to_owned(),
            ),
            (
                CliErrorKind::NoEnclosingProject,
                "no initialized project here or in any enclosing directory; \
                 establish one with `giwri init`, or name one with --project"
                    .to_owned(),
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    #[test]
    fn giwri_errors_delegate_location_and_display_to_every_layer() {
        let definition = GiwriError::from(DefinitionError::new(
            "ritual.name",
            giwri_grammar::DefinitionErrorKind::MissingKey,
        ));
        assert_eq!(definition.location(), "ritual.name");
        assert_eq!(
            definition.to_string(),
            "ritual.name: required key is missing"
        );

        let normalization = normalization_error();
        assert_eq!(normalization.location(), "metadata.started_at");
        assert!(
            normalization
                .to_string()
                .contains("no canonical JSON representation")
        );

        let cli = GiwriError::from(CliError::new("file", CliErrorKind::MissingFileArgument));
        assert_eq!(cli.location(), "file");
        assert_eq!(
            cli.to_string(),
            "file: no Ritual document was named; pass it positionally or with --file"
        );

        let lore = GiwriError::from(LoreError::new(
            "lore/rituals/head",
            giwri_lore::LoreErrorKind::RitualNotTracked("ci.toml".to_owned()),
        ));
        assert_eq!(lore.location(), "lore/rituals/head");
        assert_eq!(
            lore.to_string(),
            concat!(
                "lore/rituals/head: no project binding tracks 'ci.toml'; a Grimoire is ",
                "consumed through a [ritual.<alias>] table in giwri.toml"
            )
        );

        let cloned = cli.clone();
        assert_eq!(cloned, cli);
        assert!(format!("{cli:?}").contains("Cli"));

        let exec = GiwriError::from(crate::exec_error::ExecError::new(
            "--entry",
            crate::exec_error::ExecErrorKind::UndeclaredEntry("build".to_owned()),
        ));
        assert_eq!(exec.location(), "--entry");
        assert_eq!(
            exec.to_string(),
            "--entry: 'build' is not a declared entry of this Ritual"
        );
    }
}
