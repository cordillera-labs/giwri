#!/usr/bin/env python3
"""Apply the M2.3 Nix-provider slice to an exact checkout.

This is temporary branch-local implementation machinery. Every replacement is
anchored to current main text and refuses drift rather than guessing. The CI
probe runs it in a clean checkout, tests the result, and only then commits the
changed Rust sources back to this isolated branch. Delete this file before the
PR leaves draft.
"""
from pathlib import Path


def replace(path: str, old: str, new: str) -> None:
    p = Path(path)
    text = p.read_text()
    count = text.count(old)
    if count != 1:
        raise SystemExit(f"{path}: expected one anchor, found {count}")
    p.write_text(text.replace(old, new))


def insert_before(path: str, anchor: str, addition: str) -> None:
    replace(path, anchor, addition + anchor)


# N1: minimal provider source. We deliberately do not parse Nix URL/flake
# semantics; Nix owns that grammar. GIWRI only bounds durable text and prevents
# a source value becoming an injected CLI option/control stream.
insert_before(
    "crates/giwri-definition/src/runtime_source.rs",
    "/// Which provider ecosystem a named Runtime's `source` declares, and that\n",
    r'''/// Why an authored Nix installable cannot be carried to the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixInstallableError {
    /// No installable was named.
    Empty,
    /// A source is one argv value, never a way to inject Nix command options.
    OptionLike,
    /// Control characters make the provider invocation and durable provenance
    /// ambiguous rather than naming one installable.
    ControlCharacter,
    /// Provider provenance is bounded; the authored source must fit the same
    /// durable statement without truncation.
    TooLong,
}

impl fmt::Display for NixInstallableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a Nix Runtime source must name one installable"),
            Self::OptionLike => f.write_str(
                "a Nix Runtime source names an installable, not a Nix command option",
            ),
            Self::ControlCharacter => f.write_str(
                "a Nix Runtime source must not contain control characters",
            ),
            Self::TooLong => f.write_str(
                "a Nix Runtime source must be at most 256 characters so its exact spelling can be retained as provider provenance",
            ),
        }
    }
}

impl std::error::Error for NixInstallableError {}

/// One Nix installable handed verbatim as one argv value to ordinary Nix
/// tooling. GIWRI deliberately does not implement the installable grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixRuntimeSource {
    installable: String,
}

impl NixRuntimeSource {
    /// Parse the narrow GIWRI boundary around Nix's own installable grammar.
    ///
    /// # Errors
    ///
    /// Empty, option-like, control-bearing, or unbounded values are refused.
    pub fn parse(text: &str) -> Result<Self, NixInstallableError> {
        if text.is_empty() {
            return Err(NixInstallableError::Empty);
        }
        if text.starts_with('-') {
            return Err(NixInstallableError::OptionLike);
        }
        if text.chars().any(char::is_control) {
            return Err(NixInstallableError::ControlCharacter);
        }
        if text.chars().count() > 256 {
            return Err(NixInstallableError::TooLong);
        }
        Ok(Self {
            installable: text.to_owned(),
        })
    }

    /// The exact authored installable spelling.
    #[must_use]
    pub fn installable(&self) -> &str {
        &self.installable
    }
}

''',
)
replace(
    "crates/giwri-definition/src/runtime_source.rs",
    "pub enum RuntimeSource {\n    Oci(OciRuntimeSource),\n}\n",
    "pub enum RuntimeSource {\n    Oci(OciRuntimeSource),\n    Nix(NixRuntimeSource),\n}\n",
)
insert_before(
    "crates/giwri-definition/src/runtime_source.rs",
    "    #[test]\n    fn oci_runtime_source_wraps_its_reference() {\n",
    r'''    #[test]
    fn nix_runtime_source_preserves_one_bounded_installable_without_parsing_nix() {
        let source = NixRuntimeSource::parse("./runtime#offline").unwrap();
        assert_eq!(source.installable(), "./runtime#offline");
        assert_eq!(source.clone(), source);

        assert_eq!(NixRuntimeSource::parse(""), Err(NixInstallableError::Empty));
        assert_eq!(
            NixRuntimeSource::parse("--impure"),
            Err(NixInstallableError::OptionLike)
        );
        assert_eq!(
            NixRuntimeSource::parse("flake\n#env"),
            Err(NixInstallableError::ControlCharacter)
        );
        assert_eq!(
            NixRuntimeSource::parse(&"x".repeat(257)),
            Err(NixInstallableError::TooLong)
        );
        assert!(NixRuntimeSource::parse(&"x".repeat(256)).is_ok());

        for error in [
            NixInstallableError::Empty,
            NixInstallableError::OptionLike,
            NixInstallableError::ControlCharacter,
            NixInstallableError::TooLong,
        ] {
            assert!(!error.to_string().is_empty());
            assert!(!format!("{error:?}").is_empty());
        }
    }

''',
)

# N1 authored parsing and located diagnostics.
replace(
    "crates/giwri-definition/src/ritual.rs",
    "use crate::runtime_source::{OciReference, OciRuntimeSource, RuntimeSource};",
    "use crate::runtime_source::{NixRuntimeSource, OciReference, OciRuntimeSource, RuntimeSource};",
)
replace(
    "crates/giwri-definition/src/ritual.rs",
    r'''/// V1 admits exactly one tag, `oci`; an authored key other than `oci` is
/// refused as unknown by [`TableReader::finish`], exactly as every other
/// closed surface in this module is. A later provider's tag joins this same
/// match arm by arm, never by displacing it.
fn parse_runtime_source(value: &ValueReader<'_>) -> Result<RuntimeSource> {
    let mut reader = value.table()?;
    let oci = reader.optional("oci");
    // Claim every recognized tag before deciding one is missing, so an
    // unrecognized tag such as a future `nix` is reported as the unknown key
    // it is rather than being masked by "no `oci` was authored either".
    reader.finish()?;
    let oci = oci.ok_or_else(|| value.error(DefinitionErrorKind::MissingKey))?;
    let reference = OciReference::parse(oci.string()?)
        .map_err(|error| oci.error(DefinitionErrorKind::InvalidOciReference(error)))?;
    Ok(RuntimeSource::Oci(OciRuntimeSource::new(reference)))
}
''',
    r'''/// The source table is a closed tagged union. Exactly one provider tag is
/// authored; provider-native string grammar remains owned by that provider.
fn parse_runtime_source(value: &ValueReader<'_>) -> Result<RuntimeSource> {
    let mut reader = value.table()?;
    let oci = reader.optional("oci");
    let nix = reader.optional("nix");
    reader.finish()?;
    match (oci, nix) {
        (Some(_), Some(_)) => Err(value.error(DefinitionErrorKind::ConflictingRuntimeSources)),
        (Some(oci), None) => {
            let reference = OciReference::parse(oci.string()?)
                .map_err(|error| oci.error(DefinitionErrorKind::InvalidOciReference(error)))?;
            Ok(RuntimeSource::Oci(OciRuntimeSource::new(reference)))
        }
        (None, Some(nix)) => {
            let source = NixRuntimeSource::parse(nix.string()?)
                .map_err(|error| nix.error(DefinitionErrorKind::InvalidNixInstallable(error)))?;
            Ok(RuntimeSource::Nix(source))
        }
        (None, None) => Err(value.error(DefinitionErrorKind::MissingKey)),
    }
}
''',
)
replace(
    "crates/giwri-definition/src/ritual.rs",
    r'''    /// The `source` table is closed: only `oci` is admitted today, and an
    /// unrecognized tag or a missing one is a located rejection rather than a
    /// silently ignored key.
    #[test]
    fn the_source_table_admits_only_the_oci_tag() {
''',
    r'''    /// The source table is a closed tagged union: OCI and Nix are admitted,
    /// exactly one at a time, and no unknown provider key is ignored.
    #[test]
    fn the_source_table_admits_exactly_one_known_provider_tag() {
''',
)
replace(
    "crates/giwri-definition/src/ritual.rs",
    r'''        let unknown = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { nix = \"./runtime#offline\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .err()
        .unwrap();
        assert_eq!(
            unknown.kind(),
            &DefinitionErrorKind::UnknownKey("nix".to_owned())
        );
''',
    r'''        let nix = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { nix = \"./runtime#offline\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect("Nix is the second source tag");
        let RuntimeSource::Nix(source) = nix.runtimes[&name("agent")]
            .source
            .as_ref()
            .expect("source");
        assert_eq!(source.installable(), "./runtime#offline");

        let conflicting = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { oci = \"example.test/base:v1\", nix = \"./runtime#offline\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect_err("one Runtime has one provider source");
        assert_eq!(
            conflicting.kind(),
            &DefinitionErrorKind::ConflictingRuntimeSources
        );

        let malformed = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { nix = \"--impure\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect_err("an option is not an installable");
        assert_eq!(malformed.location(), "ritual.runtime.agent.source.nix");
        assert_eq!(
            malformed.kind(),
            &DefinitionErrorKind::InvalidNixInstallable(
                crate::runtime_source::NixInstallableError::OptionLike
            )
        );

        let unknown = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { rpm = \"package\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect_err("unknown provider tags stay closed");
        assert_eq!(unknown.kind(), &DefinitionErrorKind::UnknownKey("rpm".to_owned()));
''',
)

replace(
    "crates/giwri-definition/src/error.rs",
    "    /// A Runtime's `source.oci` is not a well-formed OCI reference.\n    InvalidOciReference(crate::runtime_source::OciReferenceError),\n",
    "    /// A Runtime's `source.oci` is not a well-formed OCI reference.\n    InvalidOciReference(crate::runtime_source::OciReferenceError),\n    /// A Runtime's `source.nix` cannot name one bounded Nix installable.\n    InvalidNixInstallable(crate::runtime_source::NixInstallableError),\n    /// More than one provider tag was authored for one Runtime source.\n    ConflictingRuntimeSources,\n",
)
replace(
    "crates/giwri-definition/src/error.rs",
    "            Self::InvalidOciReference(error) => write!(f, \"{error}\"),\n",
    "            Self::InvalidOciReference(error) => write!(f, \"{error}\"),\n            Self::InvalidNixInstallable(error) => write!(f, \"{error}\"),\n            Self::ConflictingRuntimeSources => f.write_str(\n                \"a Runtime source declares more than one provider tag; exactly one provider realizes one Runtime\",\n            ),\n",
)

# The definition identity includes the second provider source without teaching
# generic identity code Nix semantics.
replace(
    "crates/giwri-definition/src/document_normalization.rs",
    r'''        crate::runtime_source::RuntimeSource::Oci(oci) => {
            let reference = oci.reference();
            let mut members = vec![member(
                "repository",
                CanonicalJson::string(reference.repository()),
            )];
            if let Some(tag) = reference.tag() {
                members.push(member("tag", CanonicalJson::string(tag.as_str())));
            }
            if let Some(digest) = reference.digest() {
                members.push(member("digest", CanonicalJson::string(digest.as_str())));
            }
            CanonicalJson::object_of_distinct_members(vec![member(
                "oci",
                CanonicalJson::object_of_distinct_members(members),
            )])
        }
''',
    r'''        crate::runtime_source::RuntimeSource::Oci(oci) => {
            let reference = oci.reference();
            let mut members = vec![member(
                "repository",
                CanonicalJson::string(reference.repository()),
            )];
            if let Some(tag) = reference.tag() {
                members.push(member("tag", CanonicalJson::string(tag.as_str())));
            }
            if let Some(digest) = reference.digest() {
                members.push(member("digest", CanonicalJson::string(digest.as_str())));
            }
            CanonicalJson::object_of_distinct_members(vec![member(
                "oci",
                CanonicalJson::object_of_distinct_members(members),
            )])
        }
        crate::runtime_source::RuntimeSource::Nix(nix) => {
            CanonicalJson::object_of_distinct_members(vec![member(
                "nix",
                CanonicalJson::string(nix.installable()),
            )])
        }
''',
)

# N2/N3: provider adapter. It asks Nix for one output and the closure; the
# generic realization remains projections + environment + facts.
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "use giwri_definition::{Name, OciDigest, OciReference, RuntimeDefinition, RuntimeSource};",
    "use giwri_definition::{Name, NixRuntimeSource, OciDigest, OciReference, RuntimeDefinition, RuntimeSource};",
)
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "use std::path::PathBuf;\n",
    "use std::path::{Path, PathBuf};\nuse std::process::{Command, Output};\n",
)
insert_before(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "/// Either provider the executor may route a Waking's provider work through.\n",
    r'''/// The Nix provider's native shape: an immutable store closure projected at
/// its own absolute paths, plus PATH into the provider-produced environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixRealization {
    class: Name,
    identity: RealizationIdentity,
    userspace: Vec<UserspaceProjection>,
    environment: Vec<EnvironmentContribution>,
    platform: ProviderFacts,
    provenance: ProviderFacts,
}

impl RuntimeRealization for NixRealization {
    fn class(&self) -> &Name { &self.class }
    fn identity(&self) -> &RealizationIdentity { &self.identity }
    fn userspace(&self) -> &[UserspaceProjection] { &self.userspace }
    fn environment(&self) -> &[EnvironmentContribution] { &self.environment }
    fn platform(&self) -> &ProviderFacts { &self.platform }
    fn provenance(&self) -> &ProviderFacts { &self.provenance }
}

#[derive(Debug, Clone)]
struct NixCli {
    nix: PathBuf,
    nix_store: PathBuf,
}

impl NixCli {
    fn discovered() -> Self {
        Self {
            nix: PathBuf::from("nix"),
            nix_store: PathBuf::from("nix-store"),
        }
    }

    #[cfg(test)]
    fn at(nix: PathBuf, nix_store: PathBuf) -> Self { Self { nix, nix_store } }

    fn run(program: &Path, args: &[&str]) -> Result<Output, std::io::Error> {
        Command::new(program).args(args).output()
    }

    fn build(&self, installable: &str) -> Result<String, NixToolFailure> {
        let output = Self::run(
            &self.nix,
            &[
                "build",
                "--no-link",
                "--print-out-paths",
                "--no-write-lock-file",
                "--",
                installable,
            ],
        )
        .map_err(NixToolFailure::Io)?;
        one_line("nix build", output)
    }

    fn closure(&self, output_path: &str) -> Result<Vec<String>, NixToolFailure> {
        let output = Self::run(
            &self.nix_store,
            &["--query", "--requisites", output_path],
        )
        .map_err(NixToolFailure::Io)?;
        lines("nix-store --query --requisites", output)
    }

    fn version(&self) -> Result<String, NixToolFailure> {
        let output = Self::run(&self.nix, &["--version"]).map_err(NixToolFailure::Io)?;
        one_line("nix --version", output)
    }
}

#[derive(Debug)]
enum NixToolFailure {
    Io(std::io::Error),
    Exit { operation: &'static str, detail: String },
    Shape { operation: &'static str, detail: String },
}

fn stdout(operation: &'static str, output: Output) -> Result<String, NixToolFailure> {
    if !output.status.success() {
        return Err(NixToolFailure::Exit {
            operation,
            detail: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    String::from_utf8(output.stdout).map_err(|error| NixToolFailure::Shape {
        operation,
        detail: format!("stdout is not UTF-8: {error}"),
    })
}

fn one_line(operation: &'static str, output: Output) -> Result<String, NixToolFailure> {
    let text = stdout(operation, output)?;
    let values: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
    if values.len() != 1 {
        return Err(NixToolFailure::Shape {
            operation,
            detail: format!("expected exactly one non-empty stdout line, got {}", values.len()),
        });
    }
    Ok(values[0].to_owned())
}

fn lines(operation: &'static str, output: Output) -> Result<Vec<String>, NixToolFailure> {
    let text = stdout(operation, output)?;
    let mut values: Vec<String> = text
        .lines()
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    values.sort();
    values.dedup();
    if values.is_empty() {
        return Err(NixToolFailure::Shape {
            operation,
            detail: "expected at least one stdout line".to_owned(),
        });
    }
    Ok(values)
}

pub(crate) struct NixRuntimeProvider {
    provider: Name,
    cli: NixCli,
}

impl fmt::Debug for NixRuntimeProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NixRuntimeProvider")
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

impl NixRuntimeProvider {
    fn new() -> Self {
        Self { provider: canonical("nix"), cli: NixCli::discovered() }
    }

    #[cfg(test)]
    fn with_cli(cli: NixCli) -> Self {
        Self { provider: canonical("nix"), cli }
    }

    fn obtained(
        source: &NixRuntimeSource,
        output: String,
        closure: Vec<String>,
        version: String,
    ) -> Result<NixRealization, ProviderRefusal> {
        if !native_store_path(&output) {
            return Err(nix_refusal(
                "nix-invalid-output",
                source,
                &format!("Nix reported a non-/nix/store output: {output}"),
            ));
        }
        if closure.iter().any(|path| !native_store_path(path)) {
            return Err(nix_refusal(
                "nix-invalid-closure",
                source,
                "Nix reported a closure member outside /nix/store",
            ));
        }
        if !closure.iter().any(|path| path == &output) {
            return Err(nix_refusal(
                "nix-invalid-closure",
                source,
                "the Nix-reported closure does not contain its realized output",
            ));
        }
        let identity = ProviderText::new(&output).map_err(|_| {
            nix_refusal(
                "nix-invalid-output",
                source,
                "the Nix output path cannot be represented as bounded realization identity",
            )
        })?;
        let userspace = closure
            .iter()
            .map(|path| {
                let native = PathBuf::from(path);
                UserspaceProjection::new(native.clone(), native)
                    .expect("a /nix/store path is an absolute non-traversing target")
            })
            .collect();
        let environment = vec![EnvironmentContribution::new(
            "PATH",
            format!("{output}/bin"),
        )];
        Ok(NixRealization {
            class: canonical("nix-store-closure"),
            identity: RealizationIdentity::Strong(identity),
            userspace,
            environment,
            platform: ProviderFacts::none(),
            provenance: facts(&[
                ("source", source.installable().to_owned()),
                ("output", output),
                ("closure-count", closure.len().to_string()),
                ("nix-version", version),
            ]),
        })
    }
}

fn native_store_path(path: &str) -> bool {
    let path = Path::new(path);
    path.is_absolute()
        && path.starts_with("/nix/store")
        && path.components().all(|component| {
            matches!(
                component,
                std::path::Component::RootDir | std::path::Component::Normal(_)
            )
        })
        && path != Path::new("/nix/store")
}

fn nix_refusal(code: &str, source: &NixRuntimeSource, detail: &str) -> ProviderRefusal {
    ProviderRefusal::new(
        canonical(code),
        facts(&[
            ("provider", "nix".to_owned()),
            ("source", source.installable().to_owned()),
            ("detail", detail.to_owned()),
        ]),
    )
}

fn nix_tool_refusal(source: &NixRuntimeSource, failure: NixToolFailure) -> ProviderRefusal {
    let (operation, detail) = match failure {
        NixToolFailure::Io(error) => ("spawn", error.to_string()),
        NixToolFailure::Exit { operation, detail }
        | NixToolFailure::Shape { operation, detail } => (operation, detail),
    };
    ProviderRefusal::new(
        canonical("nix-tool-failed"),
        facts(&[
            ("provider", "nix".to_owned()),
            ("source", source.installable().to_owned()),
            ("operation", operation.to_owned()),
            ("detail", detail),
        ]),
    )
}

impl RuntimeProvider for NixRuntimeProvider {
    type Realization = NixRealization;

    fn provider(&self) -> &Name { &self.provider }

    fn realize(
        &self,
        authority: &ProviderAuthority<'_>,
    ) -> Result<Self::Realization, ProviderRefusal> {
        let source = match &authority.runtime().definition().source {
            Some(RuntimeSource::Nix(source)) => source,
            _ => {
                return Err(ProviderRefusal::new(
                    canonical(SOURCELESS),
                    facts(&[
                        ("provider", "nix".to_owned()),
                        ("detail", "the pinned Runtime declares no Nix source".to_owned()),
                    ]),
                ));
            }
        };
        let output = self.cli.build(source.installable()).map_err(|failure| nix_tool_refusal(source, failure))?;
        let closure = self.cli.closure(&output).map_err(|failure| nix_tool_refusal(source, failure))?;
        let version = self.cli.version().map_err(|failure| nix_tool_refusal(source, failure))?;
        Self::obtained(source, output, closure, version)
    }

    fn available(&self, realization: &Self::Realization) -> bool {
        realization.userspace.iter().all(|projection| projection.source().exists())
    }
}

''',
)
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "pub(crate) enum SelectedProvider<H: HostObservation = AmbientHost> {\n    Bootstrap(BootstrapProvider<H>),\n    Oci(OciRuntimeProvider),\n}\n",
    "pub(crate) enum SelectedProvider<H: HostObservation = AmbientHost> {\n    Bootstrap(BootstrapProvider<H>),\n    Oci(OciRuntimeProvider),\n    Nix(NixRuntimeProvider),\n}\n",
)
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "pub(crate) enum SelectedRealization {\n    Bootstrap(BootstrapRealization),\n    Oci(OciRealization),\n}\n",
    "pub(crate) enum SelectedRealization {\n    Bootstrap(BootstrapRealization),\n    Oci(OciRealization),\n    Nix(NixRealization),\n}\n",
)
for method in ["class", "identity", "userspace", "environment", "platform", "provenance"]:
    old = f"            Self::Oci(realization) => realization.{method}(),\n"
    new = old + f"            Self::Nix(realization) => realization.{method}(),\n"
    replace("crates/giwri-exec/src/hermetic_provider.rs", old, new)
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "            Self::Oci(provider) => provider.provider(),\n",
    "            Self::Oci(provider) => provider.provider(),\n            Self::Nix(provider) => provider.provider(),\n",
)
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "            Self::Oci(provider) => provider.realize(authority).map(SelectedRealization::Oci),\n",
    "            Self::Oci(provider) => provider.realize(authority).map(SelectedRealization::Oci),\n            Self::Nix(provider) => provider.realize(authority).map(SelectedRealization::Nix),\n",
)
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    r'''            (Self::Oci(provider), SelectedRealization::Oci(realization)) => {
                provider.available(realization)
            }
            _ => false,
''',
    r'''            (Self::Oci(provider), SelectedRealization::Oci(realization)) => {
                provider.available(realization)
            }
            (Self::Nix(provider), SelectedRealization::Nix(realization)) => {
                provider.available(realization)
            }
            _ => false,
''',
)
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    r'''        Some(RuntimeSource::Oci(_)) => {
            SelectedProvider::Oci(OciRuntimeProvider::under(cache_root.to_path_buf()))
        }
''',
    r'''        Some(RuntimeSource::Oci(_)) => {
            SelectedProvider::Oci(OciRuntimeProvider::under(cache_root.to_path_buf()))
        }
        Some(RuntimeSource::Nix(_)) => SelectedProvider::Nix(NixRuntimeProvider::new()),
''',
)
# Make the OCI provider total after the enum gains Nix.
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    r'''            Some(RuntimeSource::Oci(source)) => source.reference().clone(),
            // Routing never sends a sourceless Runtime here, so this is
            // totality rather than an expected path — and refusing is the
            // honest answer, since a provider that invented a reference would
            // be realizing something nobody authored.
            None => {
''',
    r'''            Some(RuntimeSource::Oci(source)) => source.reference().clone(),
            // Routing never sends any other Runtime here, so this is totality
            // rather than an expected path — and refusing is the honest answer.
            Some(RuntimeSource::Nix(_)) | None => {
''',
)
# Test fixture helper and routing.
insert_before(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "    /// The durable authority a provider cannot be asked for anything without.\n",
    r'''    pub(crate) fn nix_sourced_graph(source: &str) -> ValidatedRitual {
        graph(&format!(
            "giwri_schema = \"0.2.3\"\n[ritual]\n\
             runtime.local = {{ source = {{ nix = \"{source}\" }} }}\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n"
        ))
    }

''',
)
insert_before(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "    /// Routing never sends a sourceless Runtime to the OCI adapter, so the\n",
    r'''    #[test]
    fn a_runtime_with_a_nix_source_selects_the_nix_provider() {
        let root = temporary_root();
        let graph = nix_sourced_graph("./runtime#offline");
        let definition = graph.runtime(&fixture_name("only")).expect("declared Summon");
        let provider = select_provider(definition, root.path());
        assert!(matches!(provider, SelectedProvider::Nix(_)));
        assert_eq!(provider.provider(), &fixture_name("nix"));
        assert!(format!("{provider:?}").contains("NixRuntimeProvider"));
    }

''',
)
# Fake-tool unit conformance exercises the real Command boundary without a Nix
# installation and proves the realization stays scattered native paths.
insert_before(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "    /// Image `Config.Env` is live execution input, not bounded durable provider\n",
    r'''    #[cfg(unix)]
    fn executable(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, body).expect("write fake tool");
        let mut permissions = std::fs::metadata(path).expect("metadata").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(path, permissions).expect("executable fake tool");
    }

    #[cfg(unix)]
    #[test]
    fn nix_provider_realizes_one_native_store_closure_without_a_rootfs() {
        let tools = temporary_root();
        let nix = tools.path().join("nix");
        let nix_store = tools.path().join("nix-store");
        executable(
            &nix,
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'nix (Nix) 2.test'; exit 0; fi\n[ \"$1\" = build ] || exit 90\nprintf '%s\\n' /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-env\n",
        );
        executable(
            &nix_store,
            "#!/bin/sh\nprintf '%s\\n' /nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-lib /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-env /nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-lib\n",
        );
        let provider = NixRuntimeProvider::with_cli(NixCli::at(nix, nix_store));
        let graph = nix_sourced_graph("./runtime#offline");
        let realization = provider.realize(&authority(&provider, &graph)).expect("realized");
        assert_eq!(realization.class(), &fixture_name("nix-store-closure"));
        assert_eq!(realization.identity().strength(), RealizationStrength::Strong);
        assert_eq!(realization.userspace().len(), 2, "closure duplicates are a set");
        assert!(realization.userspace().iter().all(|projection| {
            projection.source() == projection.target()
                && projection.target().starts_with("/nix/store")
                && projection.target() != Path::new("/")
        }));
        assert_eq!(realization.environment()[0].name().as_str(), "PATH");
        assert_eq!(
            realization.environment()[0].value().as_str(),
            "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-env/bin"
        );
        assert_eq!(
            realization.provenance().get(&fixture_name("closure-count")).map(ToString::to_string),
            Some("2".to_owned())
        );
        assert_eq!(
            realization.provenance().get(&fixture_name("nix-version")).map(ToString::to_string),
            Some("nix (Nix) 2.test".to_owned())
        );
        assert!(realization.platform().is_empty());
        assert!(!provider.available(&realization), "fake store paths do not exist on the executor");
    }

    #[cfg(unix)]
    #[test]
    fn nix_provider_refuses_tool_failures_and_malformed_provider_statements() {
        fn provider_with(build_body: &str, closure_body: &str) -> (tempfile::TempDir, NixRuntimeProvider) {
            let tools = temporary_root();
            let nix = tools.path().join("nix");
            let nix_store = tools.path().join("nix-store");
            executable(&nix, build_body);
            executable(&nix_store, closure_body);
            let provider = NixRuntimeProvider::with_cli(NixCli::at(nix, nix_store));
            (tools, provider)
        }
        let graph = nix_sourced_graph("./runtime#offline");

        let (_tools, failed) = provider_with(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v; exit 0; fi\necho 'network failed' >&2\nexit 7\n",
            "#!/bin/sh\nexit 0\n",
        );
        let refusal = failed.realize(&authority(&failed, &graph)).expect_err("tool failed");
        assert_eq!(refusal.code(), &fixture_name("nix-tool-failed"));
        assert_eq!(
            refusal.provenance().get(&fixture_name("operation")).map(ToString::to_string),
            Some("nix build".to_owned())
        );

        let (_tools, multiple) = provider_with(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v; else printf 'a\\nb\\n'; fi\n",
            "#!/bin/sh\nexit 0\n",
        );
        assert_eq!(
            multiple.realize(&authority(&multiple, &graph)).expect_err("shape").code(),
            &fixture_name("nix-tool-failed")
        );

        let (_tools, bad_closure) = provider_with(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v; else echo /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-env; fi\n",
            "#!/bin/sh\necho /tmp/not-store\n",
        );
        assert_eq!(
            bad_closure.realize(&authority(&bad_closure, &graph)).expect_err("closure").code(),
            &fixture_name("nix-invalid-closure")
        );

        let (_tools, missing_output) = provider_with(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo v; else echo /nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-env; fi\n",
            "#!/bin/sh\necho /nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-lib\n",
        );
        assert_eq!(
            missing_output.realize(&authority(&missing_output, &graph)).expect_err("closure").code(),
            &fixture_name("nix-invalid-closure")
        );

        assert!(!native_store_path("/nix/store"));
        assert!(!native_store_path("relative"));
        assert!(!native_store_path("/nix/store/a/../b"));
        assert!(native_store_path("/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-env"));
    }

''',
)

# Current tests destructure RuntimeSource as if OCI were the only variant.
replace(
    "crates/giwri-exec/src/hermetic_provider.rs",
    "        let source = match definition.source.as_ref().expect(\"OCI source\") {\n            RuntimeSource::Oci(source) => source.reference().clone(),\n        };\n",
    "        let source = match definition.source.as_ref().expect(\"OCI source\") {\n            RuntimeSource::Oci(source) => source.reference().clone(),\n            RuntimeSource::Nix(_) => unreachable!(\"this fixture declares OCI\"),\n        };\n",
)

print("M2.3 patch applied")
