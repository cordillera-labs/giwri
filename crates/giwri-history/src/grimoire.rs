//! The Grimoire: one portable historical entity, and nothing else.
//!
//! The record is deliberately almost empty. It carries no root pointer, no
//! current-history pointer, no Bloodline list, and no owning project
//! (`history-authority-record-shape-sketch.md` §3, "Deliberately absent").
//! Root authority lives only on the singular `RitualRevision` whose ancestry
//! variant is `Root`, and the Grimoire does not repeat that fact. A Grimoire
//! floats across projects: project binding is ordinary `giwri.toml`
//! configuration, not a history-authority record.
//!
//! `GrimoireId` is the identity of the Grimoire-creation authority itself
//! rather than a separate `GrimoireCreatedId` (§16.4).

use crate::history_error::HistoryResult;
use crate::record_body::{
    BodyReader, BodyWriter, GrimoireId, HistoryName, read_authority, read_identity,
};
use giwri_domain::{AuthorityContext, DigestDomain};

/// One Grimoire-creation authority observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grimoire {
    id: GrimoireId,
    authority: AuthorityContext,
    label: Option<HistoryName>,
}

impl Grimoire {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::HistoryGrimoire;

    #[must_use]
    pub const fn new(
        id: GrimoireId,
        authority: AuthorityContext,
        label: Option<HistoryName>,
    ) -> Self {
        Self {
            id,
            authority,
            label,
        }
    }

    #[must_use]
    pub const fn id(&self) -> GrimoireId {
        self.id
    }

    #[must_use]
    pub const fn authority(&self) -> &AuthorityContext {
        &self.authority
    }

    /// Human-facing display metadata, which never carries identity.
    #[must_use]
    // clone-accepted: same body opening (doc, location, BodyWriter::body, id member) as every other history record; each body is written out whole
    pub const fn label(&self) -> Option<&HistoryName> {
        self.label.as_ref()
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
        writer.authority("authority", &self.authority);
        writer.optional_text("label", self.label.as_ref().map(ToString::to_string));
        writer.finish()
    }

    /// Reads one canonical record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when `bytes` are not one canonical Grimoire body.
    pub fn decode(location: &str, bytes: &[u8]) -> HistoryResult<Self> {
        let mut reader = BodyReader::body(location, bytes)?;
        let id_text = reader.text("id")?;
        let id = read_identity::<GrimoireId>(&reader, "id", &id_text)?;
        let authority = read_authority(&mut reader, "authority")?;
        let label = match reader.optional_text("label")? {
            None => None,
            Some(text) => Some(HistoryName::new(reader.member_location("label"), text)?),
        };
        reader.finish()?;
        Ok(Self::new(id, authority, label))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_fixture as fixture;
    use crate::history_fixture::NARROW_AUTHORITY;

    #[test]
    fn a_grimoire_body_is_pinned_to_exactly_these_bytes() {
        let record = fixture::grimoire(1);
        let encoded = String::from_utf8(record.to_canonical_bytes().expect("encodes"))
            .expect("canonical bytes are UTF-8");

        assert_eq!(
            encoded,
            format!(
                concat!(
                    "{{{authority},",
                    r#""id":"grimoire:01920000-0000-7000-8000-000000000001","#,
                    r#""label":"review","schema":1}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        assert_eq!(
            Grimoire::decode("grimoire:one", encoded.as_bytes()).expect("reads back"),
            record
        );
        assert_eq!(record.authority(), &fixture::authority());
        assert_eq!(record.label().map(HistoryName::as_str), Some("review"));
    }

    #[test]
    fn an_absent_label_has_no_member_at_all() {
        let record = Grimoire::new(fixture::identity_at(1), fixture::authority(), None);
        let encoded =
            String::from_utf8(record.to_canonical_bytes().expect("encodes")).expect("UTF-8");

        assert!(!encoded.contains(r#""label":"review""#), "{encoded}");
        assert_eq!(
            encoded,
            format!(
                concat!(
                    "{{{authority},",
                    r#""id":"grimoire:01920000-0000-7000-8000-000000000001","schema":1}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        let decoded = Grimoire::decode("grimoire:one", encoded.as_bytes()).expect("reads back");
        assert_eq!(decoded, record);
        assert_eq!(decoded.label(), None);
        assert_eq!(decoded.id(), fixture::identity_at::<GrimoireId>(1));
    }

    #[test]
    fn the_record_carries_no_root_pointer_and_no_owning_project() {
        let encoded =
            String::from_utf8(fixture::grimoire(1).to_canonical_bytes().expect("encodes"))
                .expect("UTF-8");

        for absent in [
            "root_revision",
            "current_revision",
            "latest_revision",
            "bloodlines",
            "owner_project",
        ] {
            assert!(
                !encoded.contains(absent),
                "the Grimoire record must not carry '{absent}': {encoded}"
            );
        }

        // A Grimoire floats across projects: a project *consumes* one and never
        // owns its identity. The provenance envelope's `project` is a different
        // fact — whose authority recorded this observation, not whose Grimoire
        // it is — so it appears exactly once, inside `authority`, and the
        // record grows no ownership pointer beside it.
        assert_eq!(
            encoded.matches(r#""project":"#).count(),
            1,
            "attribution is recorded once, in the envelope: {encoded}"
        );
        assert!(
            encoded.contains(&format!(
                r#""selection_source":"configured_default"}},"project":"{}""#,
                fixture::project()
            )),
            "and the one occurrence is the envelope's: {encoded}"
        );
    }

    #[test]
    fn a_body_that_is_not_one_canonical_grimoire_fails_closed() {
        let good = String::from_utf8(fixture::grimoire(1).to_canonical_bytes().expect("encodes"))
            .expect("UTF-8");

        let cases = [
            (good.replace(r#""label":"review","#, ""), None),
            (
                good.replace(r#""label":"review""#, r#""label":"""#),
                Some("malformed_name"),
            ),
            (
                good.replace(r#""id":"grimoire:"#, r#""id":"bloodline:"#),
                Some("record_kind_mismatch"),
            ),
            (
                good.replace(r#""label""#, r#""root_revision""#),
                Some("unknown_record_member"),
            ),
        ];
        for (bytes, code) in cases {
            match code {
                None => {
                    Grimoire::decode("grimoire:one", bytes.as_bytes())
                        .expect("an omitted label is legal");
                }
                Some(code) => assert_eq!(
                    Grimoire::decode("grimoire:one", bytes.as_bytes())
                        .expect_err("not one canonical Grimoire body")
                        .code(),
                    code,
                    "for {bytes}"
                ),
            }
        }
    }
}
