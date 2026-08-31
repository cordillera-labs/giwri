//! Where a named Runtime's executable userspace comes from, when it comes
//! from somewhere other than the bootstrap/host realization.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §2 sketches the shape
//! before it was settled: `source = { nix = "./runtime#offline" }`. Milestone
//! 2.2 O1 settles the first tag, `oci`, and the sketch's own shape is why the
//! authored key is a tagged table rather than a bare string: a later
//! provider's tag — Nix's, at Milestone 2.3 — joins the same `source` key
//! rather than displacing it or requiring a second surface.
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

/// Which provider ecosystem a named Runtime's `source` declares, and that
/// provider's own parsed reference.
///
/// V1 admits exactly one tag. The type is already the tagged union the
/// authored surface is: adding a member here — Nix's, at Milestone 2.3 — is
/// the whole of what a second provider tag costs this surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeSource {
    Oci(OciRuntimeSource),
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
            assert!(!error.to_string().is_empty());
            assert!(!format!("{error:?}").is_empty());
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
}
