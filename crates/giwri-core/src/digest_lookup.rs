//! Reconstruction of canonical digest candidates from already-computed bytes.
//!
//! This is storage lookup machinery, not hashing. A bare [`ContentRef`](crate::ContentRef)
//! carries digest bytes but intentionally carries no identity domain. Storage
//! miss-repair must therefore be able to ask whether *these already-computed
//! bytes* exist in each known domain without re-hashing unknown content.

use crate::{ContentDigest, DigestDomain};

impl ContentDigest {
    /// Constructs the canonical BLAKE3 identity candidate for `domain` using
    /// already-computed digest `bytes`.
    ///
    /// This does not claim that any content actually hashes to the candidate;
    /// callers must verify loaded bytes before trusting it. It exists for
    /// resolving concise content references against storage, where the bytes
    /// are known before the domain is.
    ///
    /// # Panics
    ///
    /// Cannot panic in practice: a known domain, the literal `b3` algorithm
    /// tag, and 32 bytes rendered as lowercase hexadecimal always form a
    /// canonical digest. The assertion is kept rather than silently coerced
    /// because a violation would mean the canonical spelling had changed
    /// underneath the lookup machinery.
    #[must_use]
    pub fn from_blake3_bytes(domain: DigestDomain, bytes: [u8; 32]) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut rendered = String::with_capacity(domain.as_str().len() + 68);
        rendered.push_str(domain.as_str());
        rendered.push_str(":b3:");
        for byte in bytes {
            rendered.push(HEX[usize::from(byte >> 4)] as char);
            rendered.push(HEX[usize::from(byte & 0x0f)] as char);
        }
        rendered
            .parse()
            .expect("known domain, algorithm, and 32 bytes always form a canonical digest")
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
