//! The `GrimoireDerivation`: fork provenance across a Grimoire boundary.
//!
//! `RitualRevision` ancestry is strictly intra-Grimoire, so cross-Grimoire
//! provenance needs a separate authority family
//! (`history-authority-record-shape-sketch.md` §12). V1 stays narrow and
//! represents the one demonstrated case — forking a new Grimoire from an
//! existing revision:
//!
//! ```text
//! Grimoire A
//!     R12
//!       |
//!       | explicit fork provenance
//!       v
//! Grimoire B
//!     R1' [Root]
//! ```
//!
//! and never `R1'.parents = [R12]`. No relation discriminator is proposed until
//! another genuinely distinct cross-Grimoire relation is demonstrated, and
//! importing external content without trustworthy source history is not
//! automatically the same fact as forking from a known source revision.

use crate::history_error::HistoryResult;
use crate::record_body::{
    BodyReader, BodyWriter, GrimoireDerivationId, RitualRevisionId, read_authority, read_identity,
};
use giwri_domain::{AuthorityContext, DigestDomain};

/// One cross-Grimoire fork provenance observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrimoireDerivation {
    id: GrimoireDerivationId,
    source_revision: RitualRevisionId,
    destination_root: RitualRevisionId,
    authority: AuthorityContext,
}

impl GrimoireDerivation {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::HistoryGrimoireDerivation;

    #[must_use]
    pub const fn new(
        id: GrimoireDerivationId,
        source_revision: RitualRevisionId,
        destination_root: RitualRevisionId,
        authority: AuthorityContext,
    ) -> Self {
        Self {
            id,
            source_revision,
            destination_root,
            authority,
        }
    }

    #[must_use]
    pub const fn id(&self) -> GrimoireDerivationId {
        self.id
    }

    #[must_use]
    pub const fn source_revision(&self) -> RitualRevisionId {
        self.source_revision
    }

    #[must_use]
    pub const fn destination_root(&self) -> RitualRevisionId {
        self.destination_root
    }

    #[must_use]
    // clone-accepted: same authority accessor and body opening as Advance and Bloodline; the body is written out whole per record
    pub const fn authority(&self) -> &AuthorityContext {
        &self.authority
    }

    /// The canonical RFC 8785 bytes of this record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when the authority context carries a wall-clock
    /// reading with no exact canonical JSON number.
    pub fn to_canonical_bytes(&self) -> HistoryResult<Vec<u8>> {
        let location = self.id.to_string();
        let mut writer = BodyWriter::body(&location);
        writer.text("id", location.clone());
        writer.text("source_revision", self.source_revision.to_string());
        writer.text("destination_root", self.destination_root.to_string());
        writer.authority("authority", &self.authority);
        writer.finish()
    }

    /// Reads one canonical record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when `bytes` are not one canonical `GrimoireDerivation`
    /// body.
    pub fn decode(location: &str, bytes: &[u8]) -> HistoryResult<Self> {
        let mut reader = BodyReader::body(location, bytes)?;
        let id_text = reader.text("id")?;
        let id = read_identity::<GrimoireDerivationId>(&reader, "id", &id_text)?;
        let source_text = reader.text("source_revision")?;
        let source_revision =
            read_identity::<RitualRevisionId>(&reader, "source_revision", &source_text)?;
        let destination_text = reader.text("destination_root")?;
        let destination_root =
            read_identity::<RitualRevisionId>(&reader, "destination_root", &destination_text)?;
        let authority = read_authority(&mut reader, "authority")?;
        reader.finish()?;
        Ok(Self::new(id, source_revision, destination_root, authority))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_fixture as fixture;
    use crate::history_fixture::NARROW_AUTHORITY;

    fn encoded(derivation: &GrimoireDerivation) -> String {
        String::from_utf8(derivation.to_canonical_bytes().expect("encodes")).expect("UTF-8")
    }

    #[test]
    fn a_derivation_body_is_pinned_to_exactly_these_bytes() {
        let record = fixture::derivation(50, 10, 11);

        assert_eq!(
            encoded(&record),
            format!(
                concat!(
                    "{{{authority},",
                    r#""destination_root":"ritual_revision:01920000-0000-7000-8000-00000000000b","#,
                    r#""id":"grimoire_derivation:01920000-0000-7000-8000-000000000032","#,
                    r#""schema":1,"#,
                    r#""source_revision":"ritual_revision:01920000-0000-7000-8000-00000000000a"}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        assert_eq!(
            GrimoireDerivation::decode("d", encoded(&record).as_bytes()).expect("reads back"),
            record
        );
        assert_eq!(record.source_revision(), fixture::identity_at(10));
        assert_eq!(record.destination_root(), fixture::identity_at(11));
        assert_eq!(
            record.id(),
            fixture::identity_at::<GrimoireDerivationId>(50)
        );
        assert_eq!(record.authority(), &fixture::authority());
    }

    /// V1 has one cross-Grimoire relation, so no relation discriminator is
    /// persisted until another genuinely distinct one is demonstrated.
    #[test]
    fn the_record_carries_no_relation_discriminator() {
        let bytes = encoded(&fixture::derivation(50, 10, 11));
        for absent in ["relation", "derivation_kind", "\"fork\"", "parents"] {
            assert!(
                !bytes.contains(absent),
                "a derivation must not carry '{absent}': {bytes}"
            );
        }
    }

    #[test]
    fn a_body_that_is_not_one_canonical_derivation_fails_closed() {
        let good = encoded(&fixture::derivation(50, 10, 11));
        let cases = [
            (
                r#""source_revision":"ritual_revision:"#,
                r#""source_revision":"grimoire:"#,
                "record_kind_mismatch",
            ),
            (
                r#""destination_root":"ritual_revision:"#,
                r#""destination_root":"grimoire:"#,
                "record_kind_mismatch",
            ),
            (
                r#""id":"grimoire_derivation:"#,
                r#""id":"grimoire:"#,
                "record_kind_mismatch",
            ),
            (
                r#""schema":1"#,
                r#""relation":"fork","schema":1"#,
                "unknown_record_member",
            ),
            (
                r#""source_revision""#,
                r#""source""#,
                "missing_record_member",
            ),
        ];
        for (from, to, code) in cases {
            let corrupted = good.replace(from, to);
            assert_ne!(corrupted, good, "the case rewrites something: {from}");
            assert_eq!(
                GrimoireDerivation::decode("d", corrupted.as_bytes())
                    .expect_err("not one canonical derivation body")
                    .code(),
                code,
                "for {from}"
            );
        }
    }
}
