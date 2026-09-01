//! Operator-facing references to immutable GIWRI content.
//!
//! A [`ContentRef`] is deliberately weaker than [`ContentDigest`]: a canonical
//! digest carries its identity domain and algorithm, while a bare reference is
//! only the 32 digest bytes rendered as 64 lowercase hexadecimal characters.
//! Bare references are resolved by storage metadata and may therefore be
//! ambiguous or absent; they never manufacture a semantic identity on their
//! own.

use crate::{ContentDigest, DigestError};
use std::fmt;
use std::str::FromStr;

/// A content reference accepted at operator-facing boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContentRef {
    /// A globally canonical GIWRI content identity.
    Canonical(ContentDigest),
    /// Digest bytes without domain or algorithm. Resolution requires the
    /// rebuildable content index (or deterministic store probing on a miss).
    Bare([u8; 32]),
}

impl ContentRef {
    /// Returns the canonical identity when this reference already carries one.
    #[must_use]
    pub const fn canonical(self) -> Option<ContentDigest> {
        match self {
            Self::Canonical(digest) => Some(digest),
            Self::Bare(_) => None,
        }
    }

    /// The 32 digest bytes common to both forms.
    #[must_use]
    pub const fn bytes(&self) -> &[u8; 32] {
        match self {
            Self::Canonical(digest) => digest.bytes(),
            Self::Bare(bytes) => bytes,
        }
    }

    /// Renders the short operator-facing form.
    #[must_use]
    pub fn bare_hex(&self) -> String {
        render_bare_hex(self.bytes())
    }

    /// Renders the canonical form when this reference carries one.
    #[must_use]
    pub fn canonical_text(&self) -> Option<String> {
        self.canonical().map(|digest| digest.to_string())
    }
}

impl From<ContentDigest> for ContentRef {
    fn from(value: ContentDigest) -> Self {
        Self::Canonical(value)
    }
}

impl fmt::Display for ContentRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.bare_hex())
    }
}

impl FromStr for ContentRef {
    type Err = DigestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.contains(':') {
            return value.parse::<ContentDigest>().map(Self::Canonical);
        }
        parse_bare(value).map(Self::Bare)
    }
}

fn parse_bare(value: &str) -> Result<[u8; 32], DigestError> {
    let raw = value.as_bytes();
    if raw.len() != 64 {
        return Err(DigestError::MalformedDigestBytes);
    }
    let mut bytes = [0_u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = (nibble(raw[index * 2])? << 4) | nibble(raw[index * 2 + 1])?;
    }
    Ok(bytes)
}

fn nibble(value: u8) -> Result<u8, DigestError> {
    match value {
        b'0'..=b'9' => Ok(value - b'0'),
        b'a'..=b'f' => Ok(value - b'a' + 10),
        _ => Err(DigestError::MalformedDigestBytes),
    }
}

/// The one canonical rendering of 32 digest bytes as 64 lowercase
/// hexadecimal characters.
///
/// Every spelling of a content identity's bytes — a bare [`ContentRef`], the
/// hex tail of a canonical [`ContentDigest`], a storage lookup key — routes
/// through here, so the workspace has exactly one opinion about what those 64
/// characters look like.
#[must_use]
pub fn render_bare_hex(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut rendered = String::with_capacity(64);
    for byte in bytes {
        rendered.push(HEX[usize::from(byte >> 4)] as char);
        rendered.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DigestDomain;

    #[test]
    fn canonical_digest_is_accepted_but_displays_as_bare_by_default() {
        let digest = ContentDigest::compute(DigestDomain::Tree, b"one tree");
        let reference: ContentRef = digest.to_string().parse().expect("canonical ref parses");

        assert_eq!(reference.canonical(), Some(digest));
        assert_eq!(reference.to_string(), reference.bare_hex());
        assert_eq!(reference.to_string().len(), 64);
        assert_eq!(reference.canonical_text(), Some(digest.to_string()));
    }

    #[test]
    fn bare_lowercase_hex_round_trips_without_inventing_a_domain() {
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"one file");
        let bare = ContentRef::from(digest).bare_hex();
        let reference: ContentRef = bare.parse().expect("bare ref parses");

        assert_eq!(reference, ContentRef::Bare(*digest.bytes()));
        assert_eq!(reference.canonical(), None);
        assert_eq!(reference.to_string(), bare);
        assert_eq!(reference.canonical_text(), None);
    }

    #[test]
    fn malformed_or_noncanonical_bare_refs_are_rejected() {
        for invalid in [
            "",
            "0",
            &"0".repeat(63),
            &"0".repeat(65),
            &"A".repeat(64),
            &format!("{}g", "0".repeat(63)),
        ] {
            assert_eq!(
                invalid.parse::<ContentRef>(),
                Err(DigestError::MalformedDigestBytes),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn the_one_hex_rendering_matches_the_canonical_digest_spelling() {
        let digest = ContentDigest::compute(DigestDomain::Tree, b"one spelling");
        let rendered = render_bare_hex(digest.bytes());
        assert_eq!(rendered.len(), 64);
        assert!(digest.to_string().ends_with(&rendered));
        assert_eq!(
            rendered.parse::<ContentRef>(),
            Ok(ContentRef::Bare(*digest.bytes()))
        );
    }

    #[test]
    fn malformed_canonical_refs_remain_canonical_digest_errors() {
        assert_eq!(
            "tree:sha256:0000000000000000000000000000000000000000000000000000000000000000"
                .parse::<ContentRef>(),
            Err(DigestError::UnknownAlgorithm)
        );
    }
}
