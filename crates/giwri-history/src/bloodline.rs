//! The Bloodline: one named maintained continuation through a Grimoire.
//!
//! The record carries no `scion`, `head`, `current_revision`, or `members[]`
//! (`history-authority-record-shape-sketch.md` §7, "Deliberately absent"). A
//! Bloodline does not own a mutable Scion pointer; selection lives entirely in
//! immutable `BloodlineAdvance` observations, and a newly created Bloodline that
//! has never selected anything is a complete, valid state.
//!
//! `BloodlineId` is the identity of the Bloodline-creation authority rather than
//! a separate `BloodlineCreatedId` (§16.4).
//!
//! # The name is not identity
//!
//! Local direct authoring refuses a second Bloodline of one name in one Grimoire
//! — see `crate::history_validation::HistoryClosure::check_bloodline_creation`.
//! That local rule does not make the name global identity. Two disconnected
//! replicas may independently create distinct Bloodlines with the same name, and
//! after convergence both remain valid with authoritative `BloodlineId`s. GIWRI
//! must not silently choose one by time, arrival order, or UUID ordering, so
//! absorption accepts the collision and name lookup reports it as ambiguous.

use crate::history_error::HistoryResult;
use crate::record_body::{
    BloodlineId, BodyReader, BodyWriter, GrimoireId, HistoryName, read_authority, read_identity,
};
use giwri_domain::{AuthorityContext, DigestDomain};

/// One Bloodline-creation authority observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bloodline {
    id: BloodlineId,
    grimoire: GrimoireId,
    name: HistoryName,
    authority: AuthorityContext,
}

impl Bloodline {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::HistoryBloodline;

    #[must_use]
    pub const fn new(
        id: BloodlineId,
        grimoire: GrimoireId,
        name: HistoryName,
        authority: AuthorityContext,
    ) -> Self {
        Self {
            id,
            grimoire,
            name,
            authority,
        }
    }

    #[must_use]
    pub const fn id(&self) -> BloodlineId {
        self.id
    }

    #[must_use]
    pub const fn grimoire(&self) -> GrimoireId {
        self.grimoire
    }

    /// The maintained continuation's name, which disambiguates nothing on its
    /// own after convergence.
    #[must_use]
    pub const fn name(&self) -> &HistoryName {
        &self.name
    }

    #[must_use]
    // clone-accepted: same accessor and body opening as Advance; history record bodies are written out whole per record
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
        writer.text("grimoire", self.grimoire.to_string());
        writer.text("name", self.name.as_str());
        writer.authority("authority", &self.authority);
        writer.finish()
    }

    /// Reads one canonical record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when `bytes` are not one canonical Bloodline body.
    pub fn decode(location: &str, bytes: &[u8]) -> HistoryResult<Self> {
        let mut reader = BodyReader::body(location, bytes)?;
        let id_text = reader.text("id")?;
        let id = read_identity::<BloodlineId>(&reader, "id", &id_text)?;
        let grimoire_text = reader.text("grimoire")?;
        let grimoire = read_identity::<GrimoireId>(&reader, "grimoire", &grimoire_text)?;
        let name_text = reader.text("name")?;
        let name = HistoryName::new(reader.member_location("name"), name_text)?;
        let authority = read_authority(&mut reader, "authority")?;
        reader.finish()?;
        Ok(Self::new(id, grimoire, name, authority))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_fixture as fixture;
    use crate::history_fixture::NARROW_AUTHORITY;

    fn encoded(bloodline: &Bloodline) -> String {
        String::from_utf8(bloodline.to_canonical_bytes().expect("encodes")).expect("UTF-8")
    }

    #[test]
    fn a_bloodline_body_is_pinned_to_exactly_these_bytes() {
        let grimoire = fixture::identity_at::<GrimoireId>(1);
        let record = fixture::bloodline(30, grimoire, "stable");

        assert_eq!(
            encoded(&record),
            format!(
                concat!(
                    "{{{authority},",
                    r#""grimoire":"grimoire:01920000-0000-7000-8000-000000000001","#,
                    r#""id":"bloodline:01920000-0000-7000-8000-00000000001e","#,
                    r#""name":"stable","schema":1}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        assert_eq!(
            Bloodline::decode("b", encoded(&record).as_bytes()).expect("reads back"),
            record
        );
        assert_eq!(record.name().as_str(), "stable");
        assert_eq!(record.grimoire(), grimoire);
        assert_eq!(record.id(), fixture::identity_at::<BloodlineId>(30));
        assert_eq!(record.authority(), &fixture::authority());
    }

    /// A Bloodline owns no mutable Scion pointer, so a newly created one that
    /// has never selected anything is a complete record rather than a partial
    /// one.
    #[test]
    fn the_record_carries_no_selection_state() {
        let bytes = encoded(&fixture::bloodline(
            30,
            fixture::identity_at::<GrimoireId>(1),
            "stable",
        ));
        for absent in ["scion", "head", "current_revision", "members"] {
            assert!(
                !bytes.contains(absent),
                "a Bloodline must not carry '{absent}': {bytes}"
            );
        }
    }

    #[test]
    fn a_body_that_is_not_one_canonical_bloodline_fails_closed() {
        let good = encoded(&fixture::bloodline(
            30,
            fixture::identity_at::<GrimoireId>(1),
            "stable",
        ));
        let cases = [
            (
                r#""name":"stable""#,
                r#""name":" stable""#,
                "malformed_name",
            ),
            (r#""name":"stable""#, r#""name":"""#, "malformed_name"),
            (
                r#""grimoire":"grimoire:"#,
                r#""grimoire":"bloodline:"#,
                "record_kind_mismatch",
            ),
            (
                r#""id":"bloodline:"#,
                r#""id":"grimoire:"#,
                "record_kind_mismatch",
            ),
            (r#""name""#, r#""label""#, "missing_record_member"),
        ];
        for (from, to, code) in cases {
            let corrupted = good.replace(from, to);
            assert_ne!(corrupted, good, "the case rewrites something: {from}");
            assert_eq!(
                Bloodline::decode("b", corrupted.as_bytes())
                    .expect_err("not one canonical Bloodline body")
                    .code(),
                code,
                "for {from} -> {to}"
            );
        }
    }
}
