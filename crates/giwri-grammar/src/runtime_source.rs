//! Where a named Runtime's executable userspace comes from, when it comes
//! from somewhere other than the bootstrap/host realization.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §2 sketches the shape
//! before it was settled: `source = { nix = "./runtime#offline" }`. Milestone
//! 2.2 O1 settles the first tag, `oci`, and the sketch's own shape is why the
//! authored key is a tagged table rather than a bare string: a second
//! provider's tag joins the same `source` key rather than displacing it or
//! requiring a second surface. Milestone 2.3 N1 takes that shape up and adds
//! the second tag, `nix`, which is the whole of what a second provider costs
//! this module: one more member of one enum, one more parsed source type, and
//! nothing rewritten.
//!
//! # Two provider grammars, held to two different standards
//!
//! The two tags are deliberately unlike each other, because the two
//! ecosystems are. An OCI reference has a short, stable, fully specified
//! grammar that this module parses into its components, so a malformed
//! reference is refused at the authored line. A Nix *installable* does not:
//! its spelling is Nix's own evolving question — flake URLs, registry
//! aliases, attribute paths — and a second implementation of it here would be
//! a second, disagreeing answer that GIWRI has no standing to give. So
//! [`NixRuntimeSource`] parses nothing about Nix. It enforces only what GIWRI
//! itself is answerable for: that the authored text names one argument rather
//! than smuggling provider command options, that it can be stated durably
//! without truncation or mangling, and that it is not empty. Everything past
//! that boundary is a question for the provider, and it is answered when the
//! provider is asked, not when the document is read.
//!
//! # The OCI reference grammar
//!
//! ```text
//! reference := repository [ ":" tag ] [ "@" digest ]
//! repository := component ( "/" component )*
//! digest := "sha256:" 64*HEXDIG
//! ```
//!
//! A `repository` is deliberately unconcerned with which of its leading path
//! components is a registry host: nothing downstream needs to split that
//! apart, so this module does not invent a distinction the grammar does not
//! need. `tag` and `digest` may both be present; when a `digest` is present
//! the reference is immutable regardless of whether a `tag` also names it.
//!
//! # Mutability is a fact about the reference, not an inference a caller makes
//!
//! [`OciReference::immutability`] states directly what §5 of
//! `agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md` requires: "a
//! digest form is IMMUTABLE, a tag (or default `latest`) is MUTABLE". A caller
//! that wants to know whether re-resolving this source could truthfully
//! disagree with an earlier resolution asks this method rather than checking
//! whether a digest field happens to be populated.

use std::collections::BTreeSet;
use std::fmt;

/// Why an authored OCI reference could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OciReferenceError {
    /// The whole reference was empty.
    Empty,
    /// The repository names no component, or one of its `/`-separated
    /// components is empty.
    EmptyRepositoryComponent,
    /// A repository component holds a character outside the accepted set:
    /// lowercase ASCII letters, digits, and `.`, `_`, `-`, `:`.
    InvalidRepositoryCharacter,
    /// The `:` that introduced a tag was followed by nothing.
    EmptyTag,
    /// A tag holds a character outside the accepted set, or does not start
    /// with an ASCII letter, digit, or `_`.
    InvalidTagCharacter,
    /// A tag is longer than the distribution specification's 128 characters,
    /// or a repository component longer than its 255.
    ///
    /// Length is part of what a registry accepts, so a reference over it is
    /// one no registry will resolve. Refusing it here means an author learns
    /// that from the definition, located at the authored line, rather than
    /// from a pull that fails when a Waking is already under way.
    OverlongComponent,
    /// The `@` that introduced a digest was followed by nothing this module
    /// recognizes as `sha256:` followed by 64 lowercase hex digits.
    MalformedDigest,
}

impl fmt::Display for OciReferenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("an OCI reference must not be empty"),
            Self::EmptyRepositoryComponent => f.write_str(
                "an OCI reference's repository must not be empty and must not contain an empty '/'-separated component",
            ),
            Self::InvalidRepositoryCharacter => f.write_str(
                "an OCI reference's repository must use only lowercase ASCII letters, digits, and '.', '_', '-', ':'",
            ),
            Self::EmptyTag => f.write_str("an OCI reference's ':' introduces a tag, which must not be empty"),
            Self::InvalidTagCharacter => f.write_str(
                "an OCI reference's tag must start with an ASCII letter, digit, or '_', and use only ASCII letters, digits, '.', '_', '-'",
            ),
            Self::OverlongComponent => f.write_str(
                "an OCI reference's tag must be at most 128 characters and each repository component at most 255",
            ),
            Self::MalformedDigest => f.write_str(
                "an OCI reference's '@' must introduce a digest of the form 'sha256:' followed by 64 lowercase hex digits",
            ),
        }
    }
}

impl std::error::Error for OciReferenceError {}

/// Whether a resolution of an [`OciReference`] may truthfully vary across
/// separate observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OciImmutability {
    /// The reference names a `sha256` digest. Every valid resolution names
    /// the same content, and a provider that could not obtain exactly that
    /// content must refuse rather than substitute something else.
    Immutable,
    /// The reference names a tag (authored or the implicit `latest`), which
    /// may legitimately resolve to a different realization after the
    /// authored tag is moved or the local cache is lost and resolution is
    /// repeated.
    Mutable,
}

/// One `tag` component of an [`OciReference`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OciTag(String);

impl OciTag {
    fn parse(text: &str) -> Result<Self, OciReferenceError> {
        if text.is_empty() {
            return Err(OciReferenceError::EmptyTag);
        }
        let first = text.as_bytes()[0];
        if !(first.is_ascii_alphanumeric() || first == b'_') {
            return Err(OciReferenceError::InvalidTagCharacter);
        }
        if !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(OciReferenceError::InvalidTagCharacter);
        }
        if text.len() > MAXIMUM_TAG {
            return Err(OciReferenceError::OverlongComponent);
        }
        Ok(Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OciTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The `sha256` digest component of an [`OciReference`].
///
/// V1 accepts exactly `sha256`; a reference naming any other digest algorithm
/// is a malformed reference, not a silently accepted one this module cannot
/// yet verify.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OciDigest(String);

impl OciDigest {
    /// Parses `text` as `sha256:` followed by 64 lowercase hex digits.
    ///
    /// Public because a digest is not only something an author writes: a
    /// provider resolving a reference is handed digests by the registry it
    /// spoke to, and every one of them has to pass through the same acceptance
    /// this module already defines. A second, provider-local spelling of the
    /// rule would be a way for the two to disagree.
    ///
    /// # Errors
    ///
    /// Returns [`OciReferenceError::MalformedDigest`] when `text` names any
    /// other algorithm, or is not exactly 64 lowercase hex digits.
    pub fn parse(text: &str) -> Result<Self, OciReferenceError> {
        let Some(hex) = text.strip_prefix("sha256:") else {
            return Err(OciReferenceError::MalformedDigest);
        };
        if hex.len() != 64
            || !hex.bytes().all(|byte| {
                byte.is_ascii_digit() || byte.is_ascii_lowercase() && byte.is_ascii_hexdigit()
            })
        {
            return Err(OciReferenceError::MalformedDigest);
        }
        Ok(Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OciDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A parsed, validated OCI reference: `registry/repository[:tag][@digest]`.
///
/// The repository is carried as authored — this module does not attempt to
/// split a registry host out of it, because nothing downstream needs that
/// split. `tag` and `digest` are independently optional; see
/// [`Self::immutability`] for what their presence or absence means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OciReference {
    repository: String,
    tag: Option<OciTag>,
    digest: Option<OciDigest>,
}

impl OciReference {
    /// Parses `text` as `repository[:tag][@sha256:digest]`.
    ///
    /// # Errors
    ///
    /// Returns [`OciReferenceError`] when `text` is empty, its repository is
    /// empty or holds a character outside the accepted set, its tag is empty
    /// or holds a character outside the accepted set, or its digest is not
    /// `sha256:` followed by exactly 64 lowercase hex digits.
    pub fn parse(text: &str) -> Result<Self, OciReferenceError> {
        if text.is_empty() {
            return Err(OciReferenceError::Empty);
        }

        let (before_digest, digest) = match text.split_once('@') {
            Some((before, digest_text)) => (before, Some(OciDigest::parse(digest_text)?)),
            None => (text, None),
        };
        if before_digest.is_empty() {
            return Err(OciReferenceError::EmptyRepositoryComponent);
        }

        // The tag separator is the ':' in the *last* '/'-separated segment,
        // so a registry host's own port (`localhost:5000/name`) is never
        // mistaken for one.
        let last_segment_start = before_digest.rfind('/').map_or(0, |index| index + 1);
        let last_segment = &before_digest[last_segment_start..];
        let (repository, tag) = match last_segment.find(':') {
            Some(colon) => {
                let tag = OciTag::parse(&last_segment[colon + 1..])?;
                (
                    before_digest[..last_segment_start + colon].to_owned(),
                    Some(tag),
                )
            }
            None => (before_digest.to_owned(), None),
        };

        validate_repository(&repository)?;
        Ok(Self {
            repository,
            tag,
            digest,
        })
    }

    /// The repository this reference names, authored path components and all.
    #[must_use]
    pub fn repository(&self) -> &str {
        &self.repository
    }

    /// The authored tag, when one was written.
    #[must_use]
    pub fn tag(&self) -> Option<&OciTag> {
        self.tag.as_ref()
    }

    /// The authored digest, when one was written.
    #[must_use]
    pub fn digest(&self) -> Option<&OciDigest> {
        self.digest.as_ref()
    }

    /// Whether every valid resolution of this reference must agree.
    #[must_use]
    pub const fn immutability(&self) -> OciImmutability {
        match self.digest {
            Some(_) => OciImmutability::Immutable,
            None => OciImmutability::Mutable,
        }
    }
}

/// The reference as it was authored: `repository[:tag][@digest]`.
///
/// Round-trips through [`OciReference::parse`], which is what makes it usable
/// both as the `source` a resolution records verbatim and as the text a
/// provider hands its own reference parser. Reassembling it rather than
/// retaining the authored string keeps one representation authoritative: a
/// reference that printed as something it would not parse back to would be a
/// second, disagreeing spelling of the same declaration.
impl fmt::Display for OciReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.repository)?;
        if let Some(tag) = &self.tag {
            write!(f, ":{tag}")?;
        }
        if let Some(digest) = &self.digest {
            write!(f, "@{digest}")?;
        }
        Ok(())
    }
}

/// The distribution specification's tag length, which is what a registry will
/// accept.
const MAXIMUM_TAG: usize = 128;

/// The same specification's path-component length. A reference over either
/// bound is one no registry resolves, so it is not a reference GIWRI can pin a
/// Runtime to.
const MAXIMUM_REPOSITORY_COMPONENT: usize = 255;

fn validate_repository(repository: &str) -> Result<(), OciReferenceError> {
    if repository.is_empty() {
        return Err(OciReferenceError::EmptyRepositoryComponent);
    }
    for component in repository.split('/') {
        if component.is_empty() {
            return Err(OciReferenceError::EmptyRepositoryComponent);
        }
        if !component.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'_' | b'-' | b':')
        }) {
            return Err(OciReferenceError::InvalidRepositoryCharacter);
        }
        if component.len() > MAXIMUM_REPOSITORY_COMPONENT {
            return Err(OciReferenceError::OverlongComponent);
        }
    }
    Ok(())
}

/// The OCI form of a Runtime `source`: the parsed, validated reference the
/// declared provider realizes.
///
/// A wrapper rather than a bare [`OciReference`] alias so [`RuntimeSource`]
/// reads as one closed tagged union whose every member is its own named type
/// — the shape a second provider's own source type joins without disturbing
/// this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OciRuntimeSource {
    reference: OciReference,
}

impl OciRuntimeSource {
    /// The OCI source naming `reference`.
    #[must_use]
    pub const fn new(reference: OciReference) -> Self {
        Self { reference }
    }

    /// The parsed, validated reference.
    #[must_use]
    pub const fn reference(&self) -> &OciReference {
        &self.reference
    }
}

/// Why an authored Nix installable is not something GIWRI can carry to the
/// provider.
///
/// Every member is a rule about the *carrying*, never about Nix. None of them
/// could be answered by asking Nix, and Nix answers none of GIWRI's questions
/// about them, which is what makes this the right boundary to hold here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NixInstallableError {
    /// The tag was authored with no installable at all, which names nothing
    /// for any provider to realize.
    Empty,
    /// The text begins with `-`, which is how a command line spells an
    /// option. A source is one argument the adapter hands the provider, never
    /// a way for a document to reach the provider's own mode switches —
    /// `--impure` above all, whose refusal is a law of this milestone rather
    /// than a preference.
    OptionLike,
    /// The text carries a control character. A newline or a NUL would make
    /// both the provider invocation and the durable provenance ambiguous
    /// about how many things were named.
    ControlCharacter,
    /// The text is longer than a durable provider statement can carry, so the
    /// exact authored spelling could not be retained beside the result it
    /// produced.
    TooLong,
}

impl fmt::Display for NixInstallableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a Nix Runtime source must name one installable"),
            Self::OptionLike => f.write_str(
                "a Nix Runtime source must name an installable rather than begin with '-', which names a Nix command option",
            ),
            Self::ControlCharacter => {
                f.write_str("a Nix Runtime source must not contain control characters")
            }
            Self::TooLong => write!(
                f,
                "a Nix Runtime source must be at most {MAXIMUM_INSTALLABLE} characters, so its exact spelling can be retained beside the realization it produced",
            ),
        }
    }
}

impl std::error::Error for NixInstallableError {}

/// The longest authored installable this surface accepts.
///
/// It is the bound a durable provider-stated value carries
/// (`giwri_engine::PROVIDER_TEXT_LIMIT`), stated here rather than imported
/// because the crate holding that constant depends on this one and not the
/// other way round. The two agree on purpose: an authored source longer than
/// a provider fact can hold would be a source whose realization could not
/// state what it was realized from, and a refusal at the authored line is a
/// better answer than a truncated provenance discovered afterwards.
const MAXIMUM_INSTALLABLE: usize = 256;

/// One Nix *installable*, carried exactly as authored, for ordinary Nix tooling
/// to interpret.
///
/// A wrapper around a `String` rather than a parsed structure, and that is the
/// point: the installable grammar belongs to Nix (module doc). What this type
/// guarantees is only what GIWRI owns — that the text names one argument, and
/// that the exact authored spelling survives into the provenance of whatever
/// it realizes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixInstallable(String);

impl NixInstallable {
    /// Parses `text` as one installable GIWRI can carry to Nix.
    ///
    /// # Errors
    ///
    /// Returns [`NixInstallableError`] when `text` is empty, begins with `-`,
    /// carries a control character, or is longer than a durable provider
    /// statement can hold. It never returns an error about Nix's own grammar,
    /// because it never asks.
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
        if text.chars().count() > MAXIMUM_INSTALLABLE {
            return Err(NixInstallableError::TooLong);
        }
        Ok(Self(text.to_owned()))
    }

    /// The installable exactly as authored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why an authored Nix package set is not one GIWRI can render.
///
/// Unlike [`NixInstallableError`], these *are* rules about Nix text, because
/// here GIWRI writes the Nix: every refused spelling is one that would either
/// reach code position in the rendered expression or name something no
/// nixpkgs revision can be pinned by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixPackageSetError {
    /// `nixpkgs` is not a full 40-character lowercase hexadecimal revision. A
    /// branch, a tag, or a short revision is a name whose meaning moves, and
    /// a package set is pinned by what it names.
    RevisionNotExact,
    /// The set names no package at all.
    Empty,
    /// The set names more packages than [`MAXIMUM_PACKAGES`].
    TooManyPackages,
    /// One entry is longer than [`MAXIMUM_PACKAGE_PATH`] characters.
    OverlongPackage,
    /// One entry is not a `.`-separated attribute path whose every component
    /// matches `[A-Za-z_][A-Za-z0-9_'-]*`.
    MalformedPackage,
    /// One entry names a package the set already names.
    DuplicatePackage(String),
}

impl fmt::Display for NixPackageSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RevisionNotExact => f.write_str(
                "a Nix package set's 'nixpkgs' must be a full 40-character lowercase hexadecimal \
                 revision; a branch, tag, or short revision names something that moves",
            ),
            Self::Empty => f.write_str("a Nix package set must name at least one package"),
            Self::TooManyPackages => write!(
                f,
                "a Nix package set may name at most {MAXIMUM_PACKAGES} packages"
            ),
            Self::OverlongPackage => write!(
                f,
                "a Nix package set entry must be at most {MAXIMUM_PACKAGE_PATH} characters"
            ),
            Self::MalformedPackage => f.write_str(
                "a Nix package set entry must be a '.'-separated attribute path whose every \
                 component starts with an ASCII letter or '_' and continues with ASCII letters, \
                 digits, '_', '\'', or '-'",
            ),
            Self::DuplicatePackage(package) => write!(
                f,
                "the Nix package set already names '{package}'; a package set names each package \
                 once"
            ),
        }
    }
}

impl std::error::Error for NixPackageSetError {}

/// The most packages one set may name (owner decision O4).
pub const MAXIMUM_PACKAGES: usize = 256;

/// The longest one package entry may be (owner decision O4).
pub const MAXIMUM_PACKAGE_PATH: usize = 128;

/// The nixpkgs revision a package set is evaluated against: exactly 40 lowercase
/// hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NixpkgsRevision(String);

impl NixpkgsRevision {
    /// Parses `text` as one full revision.
    ///
    /// # Errors
    ///
    /// Returns [`NixPackageSetError::RevisionNotExact`] for anything else.
    pub fn parse(text: &str) -> Result<Self, NixPackageSetError> {
        if text.len() == 40
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        {
            Ok(Self(text.to_owned()))
        } else {
            Err(NixPackageSetError::RevisionNotExact)
        }
    }

    /// The revision, as authored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One package a set names: a `.`-separated nixpkgs attribute path.
///
/// Ordered by its spelling, so a set of them has one order however it was
/// authored.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NixAttributePath(String);

impl NixAttributePath {
    /// Parses `text` as one attribute path.
    ///
    /// # Errors
    ///
    /// Returns [`NixPackageSetError::OverlongPackage`] past
    /// [`MAXIMUM_PACKAGE_PATH`] characters, and
    /// [`NixPackageSetError::MalformedPackage`] when any component is empty or
    /// strays outside `[A-Za-z_][A-Za-z0-9_'-]*`.
    pub fn parse(text: &str) -> Result<Self, NixPackageSetError> {
        if text.chars().count() > MAXIMUM_PACKAGE_PATH {
            return Err(NixPackageSetError::OverlongPackage);
        }
        if text.split('.').all(is_attribute_component) {
            Ok(Self(text.to_owned()))
        } else {
            Err(NixPackageSetError::MalformedPackage)
        }
    }

    /// The path, as authored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Each component, in order.
    pub fn components(&self) -> impl Iterator<Item = &str> {
        self.0.split('.')
    }
}

/// Whether `component` is one plain Nix identifier: `[A-Za-z_][A-Za-z0-9_'-]*`.
fn is_attribute_component(component: &str) -> bool {
    let mut bytes = component.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'\'' | b'-'))
}

/// A pinned nixpkgs revision and the packages to take from it.
///
/// The packages are a set: authored order is not identity, and nothing that
/// renders or records one can observe the order it was written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixPackageSet {
    nixpkgs: NixpkgsRevision,
    packages: BTreeSet<NixAttributePath>,
}

impl NixPackageSet {
    /// The set of `packages` taken from `nixpkgs`.
    ///
    /// # Errors
    ///
    /// Returns [`NixPackageSetError::Empty`] or
    /// [`NixPackageSetError::TooManyPackages`] when the set is outside its
    /// bounds.
    pub fn new(
        nixpkgs: NixpkgsRevision,
        packages: BTreeSet<NixAttributePath>,
    ) -> Result<Self, NixPackageSetError> {
        if packages.is_empty() {
            return Err(NixPackageSetError::Empty);
        }
        if packages.len() > MAXIMUM_PACKAGES {
            return Err(NixPackageSetError::TooManyPackages);
        }
        Ok(Self { nixpkgs, packages })
    }

    /// The pinned nixpkgs revision.
    #[must_use]
    pub const fn nixpkgs(&self) -> &NixpkgsRevision {
        &self.nixpkgs
    }

    /// The packages, in their one sorted order.
    #[must_use]
    pub const fn packages(&self) -> &BTreeSet<NixAttributePath> {
        &self.packages
    }
}

/// The Nix form of a Runtime `source`: either one authored installable, carried
/// for Nix to interpret, or a package set GIWRI renders into an expression of
/// its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NixRuntimeSource {
    /// `source.nix = "<installable>"`.
    Installable(NixInstallable),
    /// `source.nix = { nixpkgs = "<revision>", packages = [ … ] }`.
    PackageSet(NixPackageSet),
}

impl NixRuntimeSource {
    /// Parses `text` as the installable form.
    ///
    /// # Errors
    ///
    /// As [`NixInstallable::parse`].
    pub fn parse(text: &str) -> Result<Self, NixInstallableError> {
        NixInstallable::parse(text).map(Self::Installable)
    }

    /// The installable exactly as authored, when this is the installable form.
    #[must_use]
    pub fn installable(&self) -> Option<&str> {
        match self {
            Self::Installable(installable) => Some(installable.as_str()),
            Self::PackageSet(_) => None,
        }
    }
}

/// Which provider ecosystem a named Runtime's `source` declares, and that
/// provider's own source value.
///
/// V1 admits two tags, and the second one arriving cost this surface exactly
/// what the first predicted it would: one more member here, and no change to
/// the member already present. Two Runtimes declaring different members are
/// two environment contracts, never two spellings of one — GIWRI infers no
/// equivalence between what an OCI reference and a Nix installable realize.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeSource {
    /// An OCI reference a registry-speaking provider realizes.
    Oci(OciRuntimeSource),
    /// A Nix installable ordinary Nix tooling realizes.
    Nix(NixRuntimeSource),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_repository_has_no_tag_or_digest_and_is_mutable() {
        let reference = OciReference::parse("example.test/base").unwrap();
        assert_eq!(reference.repository(), "example.test/base");
        assert_eq!(reference.tag(), None);
        assert_eq!(reference.digest(), None);
        assert_eq!(reference.immutability(), OciImmutability::Mutable);
    }

    #[test]
    fn a_tagged_repository_is_mutable() {
        let reference = OciReference::parse("example.test/base:v1").unwrap();
        assert_eq!(reference.repository(), "example.test/base");
        assert_eq!(reference.tag().map(OciTag::as_str), Some("v1"));
        assert_eq!(reference.digest(), None);
        assert_eq!(reference.immutability(), OciImmutability::Mutable);
        assert_eq!(reference.tag().unwrap().to_string(), "v1");
    }

    #[test]
    fn a_digest_qualified_repository_is_immutable_with_or_without_a_tag() {
        let digest = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let bare = OciReference::parse(&format!("example.test/base@{digest}")).unwrap();
        assert_eq!(bare.tag(), None);
        assert_eq!(bare.digest().map(OciDigest::as_str), Some(digest));
        assert_eq!(bare.immutability(), OciImmutability::Immutable);
        assert_eq!(bare.digest().unwrap().to_string(), digest);

        let tagged = OciReference::parse(&format!("example.test/base:v1@{digest}")).unwrap();
        assert_eq!(tagged.tag().map(OciTag::as_str), Some("v1"));
        assert_eq!(tagged.digest().map(OciDigest::as_str), Some(digest));
        assert_eq!(tagged.immutability(), OciImmutability::Immutable);
    }

    /// A registry host's own port is a `:` inside a non-final path segment,
    /// never mistaken for the tag separator.
    #[test]
    fn a_registry_port_is_not_mistaken_for_a_tag_separator() {
        let reference = OciReference::parse("localhost:5000/base").unwrap();
        assert_eq!(reference.repository(), "localhost:5000/base");
        assert_eq!(reference.tag(), None);

        let with_tag = OciReference::parse("localhost:5000/base:v2").unwrap();
        assert_eq!(with_tag.repository(), "localhost:5000/base");
        assert_eq!(with_tag.tag().map(OciTag::as_str), Some("v2"));
    }

    #[test]
    fn an_empty_reference_is_rejected() {
        assert_eq!(OciReference::parse(""), Err(OciReferenceError::Empty));
    }

    #[test]
    fn an_empty_or_malformed_repository_component_is_rejected() {
        assert_eq!(
            OciReference::parse("/base"),
            Err(OciReferenceError::EmptyRepositoryComponent)
        );
        assert_eq!(
            OciReference::parse("base//more"),
            Err(OciReferenceError::EmptyRepositoryComponent)
        );
        assert_eq!(
            OciReference::parse(":v1"),
            Err(OciReferenceError::EmptyRepositoryComponent)
        );
        assert_eq!(
            OciReference::parse(&format!("@sha256:{}", "a".repeat(64))),
            Err(OciReferenceError::EmptyRepositoryComponent),
            "a digest with no repository at all names nothing to realize"
        );
        assert_eq!(
            OciReference::parse("Base"),
            Err(OciReferenceError::InvalidRepositoryCharacter),
            "uppercase is not part of the accepted repository character set"
        );
        assert_eq!(
            OciReference::parse("base name"),
            Err(OciReferenceError::InvalidRepositoryCharacter)
        );
    }

    #[test]
    fn an_empty_or_malformed_tag_is_rejected() {
        assert_eq!(
            OciReference::parse("base:"),
            Err(OciReferenceError::EmptyTag)
        );
        assert_eq!(
            OciReference::parse("base:.v1"),
            Err(OciReferenceError::InvalidTagCharacter),
            "a tag must start with a letter, digit, or underscore"
        );
        assert_eq!(
            OciReference::parse("base:v!1"),
            Err(OciReferenceError::InvalidTagCharacter)
        );
    }

    #[test]
    fn a_malformed_digest_is_rejected() {
        assert_eq!(
            OciReference::parse("base@sha512:aa"),
            Err(OciReferenceError::MalformedDigest),
            "V1 accepts only sha256"
        );
        assert_eq!(
            OciReference::parse("base@sha256:short"),
            Err(OciReferenceError::MalformedDigest)
        );
        assert_eq!(
            OciReference::parse(&format!("base@sha256:{}", "A".repeat(64))),
            Err(OciReferenceError::MalformedDigest),
            "uppercase hex is not the canonical spelling"
        );
        assert_eq!(
            OciReference::parse("base@"),
            Err(OciReferenceError::MalformedDigest)
        );
    }

    #[test]
    fn every_reference_error_has_a_stable_message() {
        for error in [
            OciReferenceError::Empty,
            OciReferenceError::EmptyRepositoryComponent,
            OciReferenceError::InvalidRepositoryCharacter,
            OciReferenceError::EmptyTag,
            OciReferenceError::InvalidTagCharacter,
            OciReferenceError::OverlongComponent,
            OciReferenceError::MalformedDigest,
        ] {
            assert_ne!(error.to_string(), "");
            assert_ne!(format!("{error:?}"), "");
        }
    }

    /// Length is part of what a registry accepts, so it is part of what a
    /// reference means. A tag over 128 characters or a repository component
    /// over 255 is one no registry resolves, and an author learns that from
    /// the definition rather than from a pull that fails mid-Waking.
    #[test]
    fn a_reference_longer_than_a_registry_accepts_is_refused_at_its_boundary() {
        assert_eq!(
            OciReference::parse(&format!("example.test/base:{}", "v".repeat(129))),
            Err(OciReferenceError::OverlongComponent)
        );
        assert!(
            OciReference::parse(&format!("example.test/base:{}", "v".repeat(128))).is_ok(),
            "the bound itself is accepted; it is the specification's own"
        );
        assert_eq!(
            OciReference::parse(&format!("example.test/{}", "b".repeat(256))),
            Err(OciReferenceError::OverlongComponent)
        );
        assert!(
            OciReference::parse(&format!("example.test/{}", "b".repeat(255))).is_ok(),
            "and a component at the bound is a component a registry serves"
        );
    }

    /// Every accepted spelling prints back to itself, which is what lets one
    /// representation serve both the recorded `source` and the text handed to
    /// a provider's own parser.
    #[test]
    fn every_accepted_reference_prints_back_to_what_it_parsed_from() {
        let digest = format!("sha256:{}", "a".repeat(64));
        for authored in [
            "example.test/base".to_owned(),
            "example.test/base:v1".to_owned(),
            "localhost:5000/base:v2".to_owned(),
            format!("example.test/base@{digest}"),
            format!("example.test/base:v1@{digest}"),
        ] {
            let reference = OciReference::parse(&authored).expect("the fixture parses");
            assert_eq!(reference.to_string(), authored);
            assert_eq!(
                OciReference::parse(&reference.to_string()),
                Ok(reference),
                "printing and parsing are one representation, not two"
            );
        }
    }

    /// Every spelling Nix itself is answerable for passes through untouched.
    /// GIWRI parses none of it, so a flake URL, a registry alias, an
    /// attribute path, and a bare store path are all one thing here: text
    /// preserved exactly.
    #[test]
    fn an_installable_is_preserved_exactly_rather_than_parsed_as_nix() {
        for authored in [
            "./runtime#offline",
            "github:owner/repo/0123456789abcdef#packages.x86_64-linux.env",
            "nixpkgs#hello",
            "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-env",
            "#not-a-comment",
        ] {
            let source = NixRuntimeSource::parse(authored).expect("GIWRI asks nothing of it");
            assert_eq!(source.installable(), Some(authored));
            assert_eq!(source.clone(), source);
        }
    }

    /// A source is one argument the adapter hands the provider. Text that
    /// would instead reach the provider's own mode switches — `--impure`
    /// above all — is refused at the authored line rather than at the
    /// invocation.
    #[test]
    fn an_installable_that_would_become_a_provider_option_is_refused() {
        for authored in ["-", "--impure", "--expr", "-f"] {
            assert_eq!(
                NixRuntimeSource::parse(authored),
                Err(NixInstallableError::OptionLike),
                "{authored} names a Nix command option, not an installable"
            );
        }
    }

    /// The remaining refusals are the two facts about carrying the text at
    /// all: that it names something, and that a durable provider statement
    /// can hold what it named.
    #[test]
    fn an_unnameable_or_unstatable_installable_is_refused() {
        assert_eq!(NixRuntimeSource::parse(""), Err(NixInstallableError::Empty));
        for authored in ["flake\n#env", "flake\0", "\u{7f}"] {
            assert_eq!(
                NixRuntimeSource::parse(authored),
                Err(NixInstallableError::ControlCharacter),
                "a control character makes the named count ambiguous"
            );
        }
        assert_eq!(
            NixRuntimeSource::parse(&"x".repeat(MAXIMUM_INSTALLABLE + 1)),
            Err(NixInstallableError::TooLong)
        );
        assert!(
            NixRuntimeSource::parse(&"x".repeat(MAXIMUM_INSTALLABLE)).is_ok(),
            "the bound itself is accepted; it is what a provider fact carries"
        );
        assert!(
            NixRuntimeSource::parse(&"é".repeat(MAXIMUM_INSTALLABLE)).is_ok(),
            "the bound counts characters, exactly as a provider fact does"
        );
    }

    #[test]
    fn every_installable_error_has_a_stable_message() {
        for error in [
            NixInstallableError::Empty,
            NixInstallableError::OptionLike,
            NixInstallableError::ControlCharacter,
            NixInstallableError::TooLong,
        ] {
            assert_ne!(error.to_string(), "");
            assert_ne!(format!("{error:?}"), "");
        }
    }

    #[test]
    fn oci_runtime_source_wraps_its_reference() {
        let reference = OciReference::parse("example.test/base:v1").unwrap();
        let source = OciRuntimeSource::new(reference.clone());
        assert_eq!(source.reference(), &reference);
        assert_eq!(source.clone(), source);

        let variant = RuntimeSource::Oci(source);
        assert_eq!(variant.clone(), variant);
        assert!(format!("{variant:?}").contains("Oci"));
    }

    /// Two Runtimes declaring different provider tags are two environment
    /// contracts. Nothing here equates them, and nothing downstream may:
    /// equal outputs would not make an OCI userspace and a Nix closure the
    /// same execution environment.
    #[test]
    fn nix_runtime_source_wraps_its_installable_and_is_not_an_oci_source() {
        let source = NixRuntimeSource::parse("./runtime#offline").expect("the fixture parses");
        assert_eq!(source.installable(), Some("./runtime#offline"));

        let variant = RuntimeSource::Nix(source);
        assert_eq!(variant.clone(), variant);
        assert!(format!("{variant:?}").contains("Nix"));
        assert_ne!(
            variant,
            RuntimeSource::Oci(OciRuntimeSource::new(
                OciReference::parse("example.test/base:v1").expect("the fixture parses")
            ))
        );
    }

    const REVISION: &str = "478c8314389ef60a6286b825d8ab363ab62f73bd";

    fn path(text: &str) -> NixAttributePath {
        NixAttributePath::parse(text).expect("the fixture parses")
    }

    /// A revision is exactly 40 lowercase hex digits. A branch, a short SHA, and
    /// uppercase hex each name something a package set cannot be pinned by.
    #[test]
    fn a_nixpkgs_revision_is_forty_lowercase_hex_digits() {
        let revision = NixpkgsRevision::parse(REVISION).expect("a full revision");
        assert_eq!(revision.as_str(), REVISION);
        for refused in [
            "nixos-unstable",
            "478c831",
            &REVISION.to_uppercase(),
            &format!("{REVISION}0"),
            "478c8314389ef60a6286b825d8ab363ab62f73bg",
            "",
        ] {
            assert_eq!(
                NixpkgsRevision::parse(refused),
                Err(NixPackageSetError::RevisionNotExact),
                "{refused}"
            );
        }
    }

    /// Every component is one plain Nix identifier, so nothing an author
    /// writes can reach code position once it is rendered as a string literal.
    #[test]
    fn an_attribute_path_is_dotted_plain_identifiers() {
        for accepted in [
            "bashInteractive",
            "python3Packages.numpy",
            "_private",
            "gcc-unwrapped",
            "haskellPackages.lens'",
            "a.b.c",
        ] {
            let parsed = path(accepted);
            assert_eq!(parsed.as_str(), accepted);
            assert_eq!(
                parsed.components().collect::<Vec<_>>(),
                accepted.split('.').collect::<Vec<_>>()
            );
        }
        for refused in [
            "",
            "a\"b",
            "a$b",
            "a\\b",
            "a b",
            "1password",
            "a..b",
            ".a",
            "a.",
            "${x}",
            "a/b",
            "é",
        ] {
            assert_eq!(
                NixAttributePath::parse(refused),
                Err(NixPackageSetError::MalformedPackage),
                "{refused}"
            );
        }
        assert!(NixAttributePath::parse(&"a".repeat(MAXIMUM_PACKAGE_PATH)).is_ok());
        assert_eq!(
            NixAttributePath::parse(&"a".repeat(MAXIMUM_PACKAGE_PATH + 1)),
            Err(NixPackageSetError::OverlongPackage)
        );
    }

    /// The set is bounded on both sides, and its order is its own.
    #[test]
    fn a_package_set_is_a_bounded_sorted_set() {
        let revision = NixpkgsRevision::parse(REVISION).expect("a full revision");
        assert_eq!(
            NixPackageSet::new(revision.clone(), BTreeSet::new()),
            Err(NixPackageSetError::Empty)
        );
        let too_many: BTreeSet<NixAttributePath> = (0..=MAXIMUM_PACKAGES)
            .map(|index| path(&format!("p{index}")))
            .collect();
        assert_eq!(
            NixPackageSet::new(revision.clone(), too_many),
            Err(NixPackageSetError::TooManyPackages)
        );
        let set = NixPackageSet::new(
            revision.clone(),
            [path("coreutils"), path("bashInteractive")].into(),
        )
        .expect("a bounded set");
        assert_eq!(set.nixpkgs(), &revision);
        assert_eq!(
            set.packages()
                .iter()
                .map(NixAttributePath::as_str)
                .collect::<Vec<_>>(),
            ["bashInteractive", "coreutils"]
        );
        let source = NixRuntimeSource::PackageSet(set);
        assert_eq!(
            source.installable(),
            None,
            "a package set names no installable"
        );
    }

    #[test]
    fn every_package_set_error_has_a_stable_message() {
        for error in [
            NixPackageSetError::RevisionNotExact,
            NixPackageSetError::Empty,
            NixPackageSetError::TooManyPackages,
            NixPackageSetError::OverlongPackage,
            NixPackageSetError::MalformedPackage,
            NixPackageSetError::DuplicatePackage("coreutils".to_owned()),
        ] {
            assert_ne!(error.to_string(), "");
            assert_ne!(format!("{error:?}"), "");
        }
        assert!(
            NixPackageSetError::DuplicatePackage("coreutils".to_owned())
                .to_string()
                .contains("'coreutils'")
        );
    }
}
