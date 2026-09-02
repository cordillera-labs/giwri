//! Reconstruction of canonical digest candidates from already-computed bytes.
//!
//! This is storage lookup machinery, not hashing. A bare [`ContentRef`](crate::ContentRef)
//! carries digest bytes but intentionally carries no identity domain. Storage
//! miss-repair must therefore be able to ask whether *these already-computed
//! bytes* exist in each known domain without re-hashing unknown content.

use crate::digest::DigestAlgorithm;
use crate::{ContentDigest, DigestDomain};

impl ContentDigest {
    /// Constructs the canonical BLAKE3 identity candidate for `domain` using
    /// already-computed digest `bytes`.
    ///
    /// This does not claim that any content actually hashes to the candidate;
    /// callers must verify loaded bytes before trusting it. It exists for
    /// resolving concise content references against storage, where the bytes
    /// are known before the domain is. The candidate is assembled through the
    /// identity's own typed representation — a known domain, the BLAKE3
    /// algorithm, and exactly 32 bytes leave nothing for a rendered-text
    /// round trip to validate.
    #[must_use]
    pub const fn from_blake3_bytes(domain: DigestDomain, bytes: [u8; 32]) -> Self {
        Self::assembled(domain, DigestAlgorithm::Blake3, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_candidate_keeps_bytes_and_changes_only_the_domain() {
        let file = ContentDigest::compute(DigestDomain::FileContent, b"payload");
        let tree = ContentDigest::from_blake3_bytes(DigestDomain::Tree, *file.bytes());

        assert_eq!(tree.domain(), DigestDomain::Tree);
        assert_eq!(tree.bytes(), file.bytes());
        assert_ne!(tree, file);
        assert!(tree.to_string().starts_with("tree:b3:"));
    }
}
