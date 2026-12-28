//! Diagnostics for the authored surface.
//!
//! Every rejection names the authored location that failed — a dotted key
//! path such as `ritual.summon.build.input[0].target` — because "invalid
//! document" is not an actionable diagnosis. The location is carried beside
//! the kind rather than duplicated into each message.

use crate::document::{SCHEMA_VERSION, SchemaVersionError};
use crate::name::{Name, NameError, SlotRefError};
use crate::scope::{CapturePatternError, ViewPathError};
use crate::secret_requirement::{EnvironmentVariableNameError, SecretFileNameError};
use giwri_domain::{LogicalPathError, ProjectIdError, RecordIdError, RecordKind};
use std::fmt;

/// What was wrong at one authored location.
#[derive(Debug, Clone, PartialEq)]
pub enum DefinitionErrorKind {
    /// The document is not well-formed TOML. Duplicate construct names land
    /// here: keyed tables make a repeated name a parse error.
    Syntax(String),
    MissingKey,
    UnknownKey(String),
    UnexpectedType {
        expected: &'static str,
        found: &'static str,
    },
    MalformedSchemaVersion(SchemaVersionError),
    /// `[project].id` is not a project identity. It is parsed rather than
    /// adopted: a project attribution that is not an identity attributes
    /// nothing.
    MalformedProjectIdentity(ProjectIdError),
    UnsupportedSchemaVersion(String),
    EmptyList,
    InvalidName(NameError),
    /// A `cache` binding's `name` is not one path component of authored
    /// name characters.
    InvalidCacheName(crate::CacheNameError),
    /// One Summon binds the same cache twice.
    DuplicateCacheName(String),
    ReservedConsumerName(Name),
    ReservedConsumerSlot(Name),
    DuplicateProducerName,
    InvalidSlotReference(SlotRefError),
    InvalidViewPath(ViewPathError),
    InvalidCapturePattern(CapturePatternError),
    /// `[capture]` states no `include`, so the manifest grants nothing. Under
    /// the allowlist the grant is what `include` says; there is no whole-root
    /// default to fall back to, and `include = []` is the spelling for an
    /// intentionally empty Capture.
    CaptureIncludeRequired,
    /// A grant `exclude` reaches the project-reserved manifest. It always
    /// participates, so the entry would be void; it is refused rather than
    /// silently ignored.
    ExcludeCoversReserved {
        /// The authored `exclude` entry.
        exclude: String,
        /// The reserved path it reaches.
        reserved: String,
    },
    /// A bound Ritual document is not included by the project's Capture grant,
    /// or an exclude removes it from that grant.
    CaptureBindingOutsideGrant {
        /// The tracked Ritual path that must be authorized explicitly.
        path: String,
    },
    UnknownValue {
        value: String,
        expected: &'static str,
    },
    /// A JSON slot/argument constraint is not a closed, realizable shape.
    InvalidJsonShape(String),
    /// An argument's authored TOML default cannot become its exact semantic JSON value.
    InvalidArgumentDefault(String),
    /// A typed invocation, visit, or producer-slot source was misspelled.
    InvalidValueSource(crate::value_source::ValueSourceError),
    /// A bounded-cycle entry annotation has an invalid local form.
    InvalidRecurrenceAnnotation(String),
    /// A value test's comparison has an invalid operator or literal set.
    InvalidValueComparison(String),
    /// An attempt test has an invalid kind or typed subtype.
    InvalidAttemptTest(String),
    /// A `retry` policy whose failures, total or delay it cannot mean.
    InvalidRetry(String),
    /// A detail test has an invalid code/evidence pairing.
    InvalidDetailTest(String),
    /// An admission predicate has incompatible or missing members.
    InvalidAdmissionPredicate(String),
    /// A declared gate outcome has an invalid selector.
    InvalidGateOutcome(String),
    /// A `[ritual.acknowledge]` entry is malformed.
    InvalidAcknowledgement(String),
    /// A typed input has an invalid destination or conflicting source.
    InvalidTypedInput(String),
    /// A non-JSON slot attempted to declare a JSON value constraint.
    ShapeOnNonJsonSlot,
    MissingCommandSlotPath(Name),
    UnexpectedSlotPath,
    MissingSummonKind,
    ConflictingSummonKind,
    CommandFieldOnBoundarySummon,
    CaptureSlotCardinality,
    CaptureSlotPath,
    /// A Capture Summon's engine-produced slot declared a stream adapter.
    CaptureSlotStream,
    CaptureSlotKind,
    PublishHasSlots,
    /// One slot declared both adapters.
    ConflictingSlotAdapter,
    /// A `limit` was declared on a slot that adapts no stream.
    LimitWithoutStreamAdapter,
    /// Two slots of one Summon claim the same payload stream.
    DuplicateStreamSlot(crate::ritual::StreamName),
    /// A stream slot declared `kind = "tree"`.
    StreamSlotKind,
    /// A stream slot's `limit`, or a Summon's `scratch`, is not an authored
    /// byte count.
    InvalidByteLimit(crate::byte_limit::ByteLimitError),
    /// A `stdin` declaration named retained failure evidence as its source.
    StdinEvidenceSource,
    /// A Summon's `timeout` is not an authored duration.
    InvalidTimeout(crate::authored_duration::AuthoredDurationError),
    /// Capabilities were declared on a Summon rather than on the named Runtime
    /// definition the Summon selects.
    CapabilitiesOnSummon,
    /// A secret requirement's `env` is not a portable process-environment
    /// variable name.
    InvalidEnvironmentVariableName(EnvironmentVariableNameError),
    /// A secret requirement's `file` is not a single ephemeral-file name.
    InvalidSecretFileName(SecretFileNameError),
    /// A secret requirement declares both delivery adapters. A secret is
    /// delivered one way; two would be two deliveries of one credential.
    ConflictingSecretDelivery,
    /// A secret requirement declares neither delivery adapter, so nothing
    /// states how the payload would receive it.
    MissingSecretDelivery,
    /// One Runtime requires the same secret reference twice.
    DuplicateSecretReference(Name),
    /// Two of one Runtime's secret requirements deliver to the same variable
    /// or the same file, so which secret lands there would depend on order.
    ///
    /// The destinations GIWRI itself names are destinations under this same
    /// rule: a file-delivered secret also claims the companion path variable
    /// [`crate::secret_path_variable`] derives from its reference, and that
    /// derivation is not injective. So this also refuses two file deliveries
    /// whose references canonicalize alike, and a companion variable already
    /// claimed by an authored `env` key or by an env-delivered secret. The
    /// target named is then the variable the payload would have received.
    DuplicateSecretDeliveryTarget(String),
    /// A gather slot name other than the one V0.0.1 defines.
    UndefinedGatherSlot(Name),
    /// The `population` gather slot declares a kind other than `collection`.
    UndefinedGatherSlotKind(crate::ritual::SlotKind),
    /// A gather's `slots` table never declares its one defined output.
    MissingGatherPopulationSlot,
    ProbabilityOutOfRange(f64),
    /// A fault rule targets the Wakings of a Summon the Ritual never declares.
    UndeclaredFaultTarget(Name),
    /// A second fault rule targets a Summon that already carries one.
    DuplicateFaultTarget(Name),
    /// A project Ritual binding names a path that is not portable.
    InvalidTrackedPath(LogicalPathError),
    /// A project Ritual binding names something that is not a record identity.
    MalformedRecordReference(RecordIdError),
    /// A project Ritual binding names a record of the wrong family — a
    /// Bloodline where the Grimoire belongs, say. The reference is durable
    /// authority, so the family it names is checked rather than assumed.
    UnexpectedRecordKind {
        expected: RecordKind,
        found: RecordKind,
    },
    /// Two project Ritual aliases claim the same tracked document.
    DuplicateTrackedPath {
        path: String,
        claimed: String,
    },
    /// A Runtime's `source.oci` is not a well-formed OCI reference.
    InvalidOciReference(crate::runtime_source::OciReferenceError),
    /// A Runtime's `source.nix` cannot name one bounded Nix installable.
    InvalidNixInstallable(crate::runtime_source::NixInstallableError),
    /// A Runtime's `source.nix` table is not a package set GIWRI can render.
    InvalidNixPackageSet(crate::runtime_source::NixPackageSetError),
    /// More than one provider tag was authored for one Runtime source.
    ConflictingRuntimeSources,
    /// One document declares both Alcoves and a contract: a parent and an
    /// imported Ritual are two roles, and nested composition is not defined.
    ConflictingComposition,
    /// A composing document reached a path that takes plain Rituals only:
    /// its Alcoves need fills, or its contract a standalone substitution.
    CompositionRequiresFills,
    /// A contract input declares a kind other than `tree`.
    NonTreeContractInput(crate::ritual::SlotKind),
    /// A contract output declares `collection`, which this slice does not
    /// carry across a composition boundary.
    CollectionContractOutput,
    /// A contract input's `standalone` names a source the surface does not
    /// define.
    InvalidStandaloneSource(String),
    /// An Alcove input's `from` is not a readable value path.
    InvalidAlcoveSource(String),
    /// A name in a composing document contains `/`, the namespace separator
    /// composition writes.
    SlashInComposingName(Name),
    /// A `giwri.toml` `fill` entry does not name an Alcove and another bound
    /// alias.
    InvalidFill(String),
    /// A `[ritual.<alias>]` binding names a `default_bloodline` but no
    /// `grimoire`: a Bloodline is a continuation through one Grimoire.
    BloodlineWithoutGrimoire,
}

impl fmt::Display for DefinitionErrorKind {
    #[allow(clippy::too_many_lines)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(message) => write!(f, "invalid TOML: {message}"),
            Self::MissingKey => f.write_str("required key is missing"),
            Self::UnknownKey(key) => write!(
                f,
                "unknown key '{key}'; the authored surface is closed and does not ignore extras"
            ),
            Self::UnexpectedType { expected, found } => {
                write!(f, "expected {expected}, found {found}")
            }
            Self::MalformedSchemaVersion(error) => write!(f, "{error}"),
            Self::MalformedProjectIdentity(error) => write!(f, "{error}"),
            Self::UnsupportedSchemaVersion(version) => write!(
                f,
                "unsupported schema version '{version}'; this build accepts '{SCHEMA_VERSION}'"
            ),
            Self::EmptyList => f.write_str("list must declare at least one entry"),
            Self::InvalidName(error) => write!(f, "{error}"),
            Self::InvalidCacheName(error) => write!(f, "{error}"),
            Self::DuplicateCacheName(name) => write!(
                f,
                "this Summon already binds the cache '{name}'; one cache is mounted at one path"
            ),
            Self::ReservedConsumerName(name) => write!(f, "'{name}' is a reserved producer name"),
            Self::ReservedConsumerSlot(name) => write!(f, "'{name}' is a reserved slot name"),
            Self::DuplicateProducerName => f.write_str(
                "Summons, expansion sites, and gathers share one producer namespace and this name is already declared",
            ),
            Self::InvalidSlotReference(error) => write!(f, "{error}"),
            Self::InvalidViewPath(error) => write!(f, "{error}"),
            Self::InvalidCapturePattern(error) => write!(f, "{error}"),
            Self::CaptureIncludeRequired => f.write_str(
                "[capture] must declare 'include': it is the grant, and there is no whole-root default; write 'include = []' to capture no project content",
            ),
            Self::ExcludeCoversReserved { exclude, reserved } => write!(
                f,
                "exclude '{exclude}' reaches the project-reserved path '{reserved}', which is always captured and cannot be excluded"
            ),
            Self::CaptureBindingOutsideGrant { path } => write!(
                f,
                "bound Ritual path '{path}' is not included by the Capture grant (or is excluded); authorize it in [capture].include"
            ),
            Self::UnknownValue { value, expected } => {
                write!(f, "unknown value '{value}'; expected one of {expected}")
            }
            Self::InvalidJsonShape(message) => write!(f, "invalid JSON shape: {message}"),
            Self::InvalidArgumentDefault(message) => {
                write!(f, "invalid invocation argument default: {message}")
            }
            Self::InvalidValueSource(error) => write!(f, "invalid value source: {error}"),
            Self::InvalidRecurrenceAnnotation(message) => {
                write!(f, "invalid recurrence annotation: {message}")
            }
            Self::InvalidValueComparison(message) => {
                write!(f, "invalid comparison: {message}")
            }
            Self::InvalidAttemptTest(message) => {
                write!(f, "invalid attempt predicate: {message}")
            }
            Self::InvalidRetry(message) => write!(f, "invalid retry policy: {message}"),
            Self::InvalidDetailTest(message) => {
                write!(f, "invalid detail predicate: {message}")
            }
            Self::InvalidAdmissionPredicate(message) => write!(f, "invalid admission predicate: {message}"),
            Self::InvalidGateOutcome(message) => write!(f, "invalid gate outcome: {message}"),
            Self::InvalidAcknowledgement(message) => {
                write!(f, "invalid acknowledgement: {message}")
            }
            Self::InvalidTypedInput(message) => write!(f, "invalid typed input: {message}"),
            Self::ShapeOnNonJsonSlot => f.write_str("only a 'json' slot may declare 'shape'"),
            Self::MissingCommandSlotPath(name) => write!(
                f,
                "command Summon slot '{name}' is observed through the private filesystem and requires a path"
            ),
            Self::UnexpectedSlotPath => f.write_str(
                "a gather slot is engine-produced and has no filesystem path adapter",
            ),
            Self::MissingSummonKind => f.write_str(
                "a Summon declares exactly one of 'command', 'capture', or 'publish'",
            ),
            Self::ConflictingSummonKind => f.write_str(
                "'command', 'capture', and 'publish' are mutually exclusive Summon kinds",
            ),
            Self::CommandFieldOnBoundarySummon => f.write_str(
                "Capture and Publish are engine-side boundary Summons and cannot declare command-only reuse, runtime, retry, ambiguous-retry, timeout, scratch, stdin, diagnostic-capture, input, or binding fields",
            ),
            Self::CaptureSlotCardinality => f.write_str(
                "a Capture Summon declares exactly one immutable file or tree slot",
            ),
            Self::CaptureSlotPath => f.write_str(
                "a Capture Summon slot is engine-produced and therefore has no authored view path",
            ),
            Self::CaptureSlotStream => f.write_str(
                "a Capture Summon has no payload, so it has no output stream a slot could adapt; its one slot is engine-produced from project state",
            ),
            Self::ConflictingSlotAdapter => f.write_str(
                "a slot is observed through exactly one adapter: 'path' reads a node of the terminal execution view, and 'stream' assembles bytes that were never in the view at all",
            ),
            Self::LimitWithoutStreamAdapter => f.write_str(
                "'limit' is the ceiling a stream capture is enforced under and belongs to a slot that declares 'stream'",
            ),
            Self::DuplicateStreamSlot(stream) => write!(
                f,
                "two slots claim '{stream}', and nothing on this surface says how one sequence of bytes divides between two named values; a command that wants both streams in one value writes '2>&1'"
            ),
            Self::StreamSlotKind => f.write_str(
                "a stream slot's bytes are 'file' or 'collection'; a byte stream has no directory structure to be observed as a tree",
            ),
            Self::InvalidByteLimit(error) => write!(f, "{error}"),
            Self::StdinEvidenceSource => f.write_str(
                "'stdin' materializes one declared immutable value and reads it from 'from'; retained failure evidence has no standard-input form",
            ),
            Self::CaptureSlotKind => f.write_str(
                "a Capture Summon slot must be 'file' or 'tree', never 'collection'",
            ),
            Self::PublishHasSlots => f.write_str(
                "a Publish Summon is a dataflow sink and declares no value slots",
            ),
            Self::InvalidTimeout(error) => write!(f, "{error}"),
            Self::CapabilitiesOnSummon => f.write_str(
                "capabilities are declared on the named Runtime a Summon selects, never on the Summon; a Summon that needs less authority selects a smaller Runtime",
            ),
            Self::InvalidEnvironmentVariableName(error) => write!(f, "{error}"),
            Self::InvalidSecretFileName(error) => write!(f, "{error}"),
            Self::ConflictingSecretDelivery => f.write_str(
                "a secret requirement declares either 'env' or 'file', never both; one credential is delivered one way",
            ),
            Self::MissingSecretDelivery => f.write_str(
                "a secret requirement must declare a delivery adapter: 'env' for a process-environment variable, or 'file' for an ephemeral file",
            ),
            Self::DuplicateSecretReference(reference) => write!(
                f,
                "this Runtime already requires the secret '{reference}', and it requires each secret once"
            ),
            Self::DuplicateSecretDeliveryTarget(target) => write!(
                f,
                "this Runtime already delivers a secret to '{target}', and which credential landed there would otherwise depend on authored order"
            ),
            Self::UndefinedGatherSlot(name) => write!(
                f,
                "gather slot '{name}' is not defined; V0.0.1 defines only the 'population' Gather output, and richer projections require a future giwri_schema version"
            ),
            Self::UndefinedGatherSlotKind(kind) => write!(
                f,
                "gather slot 'population' declares kind '{kind}', but a 'file' or 'tree' Gather slot would claim materialization semantics this schema version has not defined"
            ),
            Self::MissingGatherPopulationSlot => f.write_str(
                "the V0.0.1 Gather declares exactly the 'population' collection output, and this gather's 'slots' table never declares it",
            ),
            Self::ProbabilityOutOfRange(probability) => {
                write!(f, "probability {probability} must be between 0 and 1")
            }
            Self::UndeclaredFaultTarget(target) => write!(
                f,
                "fault rule target '{target}' is not a declared Summon, and a fault campaign targets the Wakings of a declared Summon"
            ),
            Self::DuplicateFaultTarget(target) => write!(
                f,
                "Summon '{target}' already carries a fault rule, and it carries at most one: a precedence order between competing rules would be a rule GIWRI never states"
            ),
            Self::InvalidTrackedPath(error) => write!(f, "{error}"),
            Self::MalformedRecordReference(error) => write!(f, "{error}"),
            Self::UnexpectedRecordKind { expected, found } => write!(
                f,
                "this binding names a {expected} record and was given a {found} record"
            ),
            Self::DuplicateTrackedPath { path, claimed } => write!(
                f,
                "the alias '{claimed}' already tracks '{path}', and a document is bound at most once"
            ),
            Self::InvalidOciReference(error) => write!(f, "{error}"),
            Self::InvalidNixInstallable(error) => write!(f, "{error}"),
            Self::InvalidNixPackageSet(error) => write!(f, "{error}"),
            Self::ConflictingRuntimeSources => f.write_str(
                "a Runtime source declares more than one provider tag; exactly one provider realizes one Runtime",
            ),
            Self::ConflictingComposition => f.write_str(
                "a document declares Alcoves or restates a contract, never both: a Ritual that fills an Alcove cannot itself declare one yet",
            ),
            Self::CompositionRequiresFills => f.write_str(
                "this document takes part in composition, so it must be loaded through the composer: its Alcoves need fills, or its contract its standalone sources",
            ),
            Self::NonTreeContractInput(kind) => write!(
                f,
                "a contract input is a 'tree' in this slice, and this one declares '{kind}'"
            ),
            Self::CollectionContractOutput => f.write_str(
                "a contract output is a 'file', 'tree' or 'json' in this slice, and this one declares 'collection'",
            ),
            Self::InvalidStandaloneSource(source) => write!(
                f,
                "'{source}' is not a standalone source; a contract input reads 'project.capture' when its Ritual runs on its own"
            ),
            Self::InvalidAlcoveSource(error) => write!(f, "invalid Alcove input source: {error}"),
            Self::SlashInComposingName(name) => write!(
                f,
                "'{name}' contains '/', which composition writes between an Alcove and the names it imports; a composing document's names may not use it"
            ),
            Self::InvalidFill(message) => write!(f, "invalid fill: {message}"),
            Self::BloodlineWithoutGrimoire => f.write_str(
                "a default_bloodline continues one Grimoire, and this binding names no grimoire; `giwri ritual track` reports both",
            ),
        }
    }
}

/// A rejection of an authored document, located at the key that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct DefinitionError {
    location: String,
    kind: DefinitionErrorKind,
}

impl DefinitionError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: DefinitionErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    /// The authored key path that failed, such as
    /// `ritual.summon.build.input[0].target`.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &DefinitionErrorKind {
        &self.kind
    }
}

impl fmt::Display for DefinitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for DefinitionError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_requirement::{EnvironmentVariableNameError, SecretFileNameError};
    use giwri_domain::LogicalPathError;

    #[test]
    fn errors_render_their_location_and_kind() {
        let error = DefinitionError::new(
            "ritual.summon.build.input[0].target",
            DefinitionErrorKind::MissingKey,
        );
        assert_eq!(error.location(), "ritual.summon.build.input[0].target");
        assert_eq!(error.kind(), &DefinitionErrorKind::MissingKey);
        assert_eq!(
            error.to_string(),
            "ritual.summon.build.input[0].target: required key is missing"
        );
    }

    /// The kinds that reject a document's shape and vocabulary.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the table asserts the public diagnostic for every shape-validation failure in one conformance test"
    )]
    fn every_shape_error_kind_has_a_stable_message() {
        let cases = [
            (
                DefinitionErrorKind::Syntax("expected a value".to_owned()),
                "invalid TOML: expected a value",
            ),
            (DefinitionErrorKind::MissingKey, "required key is missing"),
            (
                DefinitionErrorKind::UnknownKey("commnd".to_owned()),
                "unknown key 'commnd'; the authored surface is closed and does not ignore extras",
            ),
            (
                DefinitionErrorKind::UnexpectedType {
                    expected: "a table",
                    found: "integer",
                },
                "expected a table, found integer",
            ),
            (
                DefinitionErrorKind::MalformedSchemaVersion(SchemaVersionError::ComponentCount),
                "schema version must be written as '<major>.<minor>.<patch>'",
            ),
            (
                DefinitionErrorKind::UnsupportedSchemaVersion("0.0.2".to_owned()),
                "unsupported schema version '0.0.2'; this build accepts '0.6.0'",
            ),
            (
                DefinitionErrorKind::CaptureBindingOutsideGrant {
                    path: "rituals/ci.toml".to_owned(),
                },
                "bound Ritual path 'rituals/ci.toml' is not included by the Capture grant (or is excluded); authorize it in [capture].include",
            ),
            (
                DefinitionErrorKind::EmptyList,
                "list must declare at least one entry",
            ),
            (
                DefinitionErrorKind::InvalidName(NameError::Empty),
                "name must not be empty",
            ),
            (
                DefinitionErrorKind::InvalidCacheName(crate::CacheNameError::PathSeparator),
                "a cache name must not contain '/': it names one path component beneath .giwri/cache",
            ),
            (
                DefinitionErrorKind::DuplicateCacheName("target".to_owned()),
                "this Summon already binds the cache 'target'; one cache is mounted at one path",
            ),
            (
                DefinitionErrorKind::DuplicateProducerName,
                "Summons, expansion sites, and gathers share one producer namespace and this name is already declared",
            ),
            (
                DefinitionErrorKind::InvalidSlotReference(SlotRefError::MissingSeparator),
                "slot reference must be written as 'producer.slot'",
            ),
            (
                DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative),
                "view path must be absolute and start with '/'",
            ),
            (
                DefinitionErrorKind::InvalidCapturePattern(CapturePatternError::Path(
                    LogicalPathError::Absolute,
                )),
                "capture pattern is not a portable path: logical path must be relative",
            ),
            (
                DefinitionErrorKind::UnknownValue {
                    value: "always".to_owned(),
                    expected: "\"never\", \"exact\"",
                },
                "unknown value 'always'; expected one of \"never\", \"exact\"",
            ),
            (
                DefinitionErrorKind::InvalidJsonShape("unknown shape member".to_owned()),
                "invalid JSON shape: unknown shape member",
            ),
            (
                DefinitionErrorKind::InvalidArgumentDefault("not a JSON scalar".to_owned()),
                "invalid invocation argument default: not a JSON scalar",
            ),
            (
                DefinitionErrorKind::InvalidValueSource(
                    crate::value_source::ValueSourceError::Malformed(
                        SlotRefError::MissingSeparator,
                    ),
                ),
                "invalid value source: slot reference must be written as 'producer.slot'",
            ),
            (
                DefinitionErrorKind::InvalidRecurrenceAnnotation("missing max_visits".to_owned()),
                "invalid recurrence annotation: missing max_visits",
            ),
            (
                DefinitionErrorKind::InvalidValueComparison("multiple operators".to_owned()),
                "invalid comparison: multiple operators",
            ),
            (
                DefinitionErrorKind::InvalidAttemptTest("unknown attempt kind".to_owned()),
                "invalid attempt predicate: unknown attempt kind",
            ),
            (
                DefinitionErrorKind::InvalidRetry("attempts must be from 2 to 10".to_owned()),
                "invalid retry policy: attempts must be from 2 to 10",
            ),
            (
                DefinitionErrorKind::InvalidDetailTest("evidence mismatch".to_owned()),
                "invalid detail predicate: evidence mismatch",
            ),
            (
                DefinitionErrorKind::InvalidAdmissionPredicate("bad form".to_owned()),
                "invalid admission predicate: bad form",
            ),
            (
                DefinitionErrorKind::InvalidGateOutcome("bad selector".to_owned()),
                "invalid gate outcome: bad selector",
            ),
            (
                DefinitionErrorKind::InvalidTypedInput("missing source".to_owned()),
                "invalid typed input: missing source",
            ),
            (
                DefinitionErrorKind::ShapeOnNonJsonSlot,
                "only a 'json' slot may declare 'shape'",
            ),
        ];

        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// The kinds that reject a boundary Summon's authored shape.
    ///
    /// Boundary Summons are engine-side transitions rather than payload
    /// launches, so each refusal has to say *which* command-shaped assumption
    /// does not apply rather than reporting a generic unknown key.
    #[test]
    fn every_boundary_summon_error_kind_has_a_stable_message() {
        let cases = [
            (
                DefinitionErrorKind::MissingCommandSlotPath(Name::new("report").unwrap()),
                concat!(
                    "command Summon slot 'report' is observed through the private ",
                    "filesystem and requires a path"
                ),
            ),
            (
                DefinitionErrorKind::MissingSummonKind,
                "a Summon declares exactly one of 'command', 'capture', or 'publish'",
            ),
            (
                DefinitionErrorKind::ConflictingSummonKind,
                "'command', 'capture', and 'publish' are mutually exclusive Summon kinds",
            ),
            (
                DefinitionErrorKind::CommandFieldOnBoundarySummon,
                concat!(
                    "Capture and Publish are engine-side boundary Summons and cannot ",
                    "declare command-only reuse, runtime, retry, ambiguous-retry, ",
                    "timeout, scratch, stdin, diagnostic-capture, input, or binding fields"
                ),
            ),
            (
                DefinitionErrorKind::CaptureSlotCardinality,
                "a Capture Summon declares exactly one immutable file or tree slot",
            ),
            (
                DefinitionErrorKind::CaptureSlotPath,
                concat!(
                    "a Capture Summon slot is engine-produced and therefore has no ",
                    "authored view path"
                ),
            ),
            (
                DefinitionErrorKind::CaptureSlotStream,
                concat!(
                    "a Capture Summon has no payload, so it has no output stream a slot ",
                    "could adapt; its one slot is engine-produced from project state"
                ),
            ),
            (
                DefinitionErrorKind::CaptureSlotKind,
                "a Capture Summon slot must be 'file' or 'tree', never 'collection'",
            ),
            (
                DefinitionErrorKind::ConflictingSlotAdapter,
                concat!(
                    "a slot is observed through exactly one adapter: 'path' reads a node of ",
                    "the terminal execution view, and 'stream' assembles bytes that were ",
                    "never in the view at all"
                ),
            ),
            (
                DefinitionErrorKind::LimitWithoutStreamAdapter,
                concat!(
                    "'limit' is the ceiling a stream capture is enforced under and belongs ",
                    "to a slot that declares 'stream'"
                ),
            ),
            (
                DefinitionErrorKind::DuplicateStreamSlot(crate::ritual::StreamName::Stderr),
                concat!(
                    "two slots claim 'stderr', and nothing on this surface says how one ",
                    "sequence of bytes divides between two named values; a command that ",
                    "wants both streams in one value writes '2>&1'"
                ),
            ),
            (
                DefinitionErrorKind::StreamSlotKind,
                concat!(
                    "a stream slot's bytes are 'file' or 'collection'; a byte stream has no ",
                    "directory structure to be observed as a tree"
                ),
            ),
            (
                DefinitionErrorKind::InvalidByteLimit(crate::byte_limit::ByteLimitError::ZeroCount),
                "byte limit must be positive; a ceiling of no bytes is not a ceiling",
            ),
            (
                DefinitionErrorKind::StdinEvidenceSource,
                concat!(
                    "'stdin' materializes one declared immutable value and reads it from ",
                    "'from'; retained failure evidence has no standard-input form"
                ),
            ),
            (
                DefinitionErrorKind::PublishHasSlots,
                "a Publish Summon is a dataflow sink and declares no value slots",
            ),
        ];

        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// The kinds that reject a project Ritual binding.
    #[test]
    fn every_project_binding_error_kind_has_a_stable_message() {
        let malformed_reference = "not-an-identity"
            .parse::<giwri_domain::RecordId>()
            .expect_err("that is not a record identity");
        let cases = [
            (
                DefinitionErrorKind::InvalidTrackedPath(LogicalPathError::Absolute),
                "logical path must be relative".to_owned(),
            ),
            (
                DefinitionErrorKind::MalformedRecordReference(malformed_reference.clone()),
                malformed_reference.to_string(),
            ),
            (
                DefinitionErrorKind::UnexpectedRecordKind {
                    expected: giwri_domain::RecordKind::Grimoire,
                    found: giwri_domain::RecordKind::Bloodline,
                },
                "this binding names a grimoire record and was given a bloodline record".to_owned(),
            ),
            (
                DefinitionErrorKind::DuplicateTrackedPath {
                    path: "ci.toml".to_owned(),
                    claimed: "review".to_owned(),
                },
                "the alias 'review' already tracks 'ci.toml', and a document is bound at most once"
                    .to_owned(),
            ),
            (
                DefinitionErrorKind::InvalidOciReference(
                    crate::runtime_source::OciReferenceError::Empty,
                ),
                "an OCI reference must not be empty".to_owned(),
            ),
            (
                DefinitionErrorKind::InvalidNixInstallable(
                    crate::runtime_source::NixInstallableError::Empty,
                ),
                "a Nix Runtime source must name one installable".to_owned(),
            ),
            (
                DefinitionErrorKind::InvalidNixPackageSet(
                    crate::runtime_source::NixPackageSetError::Empty,
                ),
                "a Nix package set must name at least one package".to_owned(),
            ),
            (
                DefinitionErrorKind::ConflictingRuntimeSources,
                "a Runtime source declares more than one provider tag; exactly one provider \
                 realizes one Runtime"
                    .to_owned(),
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// The kinds that reject a Runtime's declared secret requirements.
    #[test]
    fn every_secret_requirement_error_kind_has_a_stable_message() {
        let cases = [
            (
                DefinitionErrorKind::InvalidEnvironmentVariableName(
                    EnvironmentVariableNameError::LeadingDigit,
                ),
                "environment-variable name must not start with a digit",
            ),
            (
                DefinitionErrorKind::InvalidSecretFileName(SecretFileNameError::Separator),
                concat!(
                    "secret file name must be one path component; GIWRI owns where the file is ",
                    "placed"
                ),
            ),
            (
                DefinitionErrorKind::ConflictingSecretDelivery,
                concat!(
                    "a secret requirement declares either 'env' or 'file', never both; one ",
                    "credential is delivered one way"
                ),
            ),
            (
                DefinitionErrorKind::MissingSecretDelivery,
                concat!(
                    "a secret requirement must declare a delivery adapter: 'env' for a ",
                    "process-environment variable, or 'file' for an ephemeral file"
                ),
            ),
            (
                DefinitionErrorKind::DuplicateSecretReference(Name::new("github").unwrap()),
                concat!(
                    "this Runtime already requires the secret 'github', and it requires each ",
                    "secret once"
                ),
            ),
            (
                DefinitionErrorKind::DuplicateSecretDeliveryTarget("API_KEY".to_owned()),
                concat!(
                    "this Runtime already delivers a secret to 'API_KEY', and which credential ",
                    "landed there would otherwise depend on authored order"
                ),
            ),
        ];

        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// The kinds that reject a locally well-formed construct on its own rules.
    #[test]
    fn every_construct_rule_error_kind_has_a_stable_message() {
        let cases = [
            (
                DefinitionErrorKind::UnexpectedSlotPath,
                "a gather slot is engine-produced and has no filesystem path adapter",
            ),
            (
                DefinitionErrorKind::InvalidTimeout(
                    crate::authored_duration::AuthoredDurationError::ZeroCount,
                ),
                "duration must be positive; a ceiling of no time is not a ceiling",
            ),
            (
                DefinitionErrorKind::CapabilitiesOnSummon,
                concat!(
                    "capabilities are declared on the named Runtime a Summon selects, never on ",
                    "the Summon; a Summon that needs less authority selects a smaller Runtime"
                ),
            ),
            (
                DefinitionErrorKind::UndefinedGatherSlot(Name::new("extra").unwrap()),
                concat!(
                    "gather slot 'extra' is not defined; V0.0.1 defines only the 'population' ",
                    "Gather output, and richer projections require a future giwri_schema version"
                ),
            ),
            (
                DefinitionErrorKind::UndefinedGatherSlotKind(crate::ritual::SlotKind::File),
                concat!(
                    "gather slot 'population' declares kind 'file', but a 'file' or 'tree' ",
                    "Gather slot would claim materialization semantics this schema version has ",
                    "not defined"
                ),
            ),
            (
                DefinitionErrorKind::MissingGatherPopulationSlot,
                concat!(
                    "the V0.0.1 Gather declares exactly the 'population' collection output, and ",
                    "this gather's 'slots' table never declares it"
                ),
            ),
            (
                DefinitionErrorKind::ProbabilityOutOfRange(1.5),
                "probability 1.5 must be between 0 and 1",
            ),
            (
                DefinitionErrorKind::UndeclaredFaultTarget(Name::new("unit-tests").unwrap()),
                concat!(
                    "fault rule target 'unit-tests' is not a declared Summon, and a fault ",
                    "campaign targets the Wakings of a declared Summon"
                ),
            ),
            (
                DefinitionErrorKind::DuplicateFaultTarget(Name::new("unit-tests").unwrap()),
                concat!(
                    "Summon 'unit-tests' already carries a fault rule, and it carries at most ",
                    "one: a precedence order between competing rules would be a rule GIWRI ",
                    "never states"
                ),
            ),
        ];

        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }
}
