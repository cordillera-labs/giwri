//! The `TetherResolution`: additive ancestry authority, and nothing more.
//!
//! The record means exactly one thing
//! (`history-authority-record-shape-sketch.md` §5):
//!
//! > For `subject`, every listed parent relation is now authoritatively
//! > asserted as true ancestry.
//!
//! It is additive. The original `RitualRevision` is not rewritten, and a later
//! `TetherResolution` may add another true parent relation without invalidating an
//! earlier one. Two replicas that independently knew different true parents for
//! the same revision converge into ordinary reticulate multi-parent ancestry by
//! set union — not into a second-order tether conflict, because the underlying
//! authority relation already has a lawful composition.
//!
//! The record deliberately carries no `bloodline`, `scion`, `component`,
//! `observed_frontier`, or `tethered` flag. Tethering changes ancestry authority
//! only; any Bloodline selection afterwards is a separate optional
//! `BloodlineAdvance`, and if that follow-up is declined, cancelled, or fails,
//! the truthful tether remains recorded and Bloodline history is unchanged.
//!
//! Whether the Grimoire is redundantly persisted here is a physical-schema
//! choice, and this encoding takes the non-redundant one: the subject names its
//! Grimoire, and validation checks every asserted parent through that relation.

use crate::history_error::HistoryResult;
use crate::record_body::{
    BodyReader, BodyWriter, RitualRevisionId, TetherResolutionId, read_authority, read_identity,
};
use crate::ritual_revision::ParentSet;
use giwri_domain::{AuthorityContext, DigestDomain};

/// One ancestry-resolution authority observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TetherResolution {
    id: TetherResolutionId,
    subject: RitualRevisionId,
    parents: ParentSet,
    authority: AuthorityContext,
}

impl TetherResolution {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::HistoryTetherResolution;

    #[must_use]
    pub const fn new(
        id: TetherResolutionId,
        subject: RitualRevisionId,
        parents: ParentSet,
        authority: AuthorityContext,
    ) -> Self {
        Self {
            id,
            subject,
            parents,
            authority,
        }
    }

    #[must_use]
    pub const fn id(&self) -> TetherResolutionId {
        self.id
    }

    #[must_use]
    pub const fn subject(&self) -> RitualRevisionId {
        self.subject
    }

    /// The parent relations this observation asserts as genuine ancestry.
    #[must_use]
    pub fn parents(&self) -> &[RitualRevisionId] {
        self.parents.as_slice()
    }

    #[must_use]
    // clone-accepted: same authority accessor and body opening as Advance; written out whole per record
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
        writer.text("subject", self.subject.to_string());
        writer.list("parents", self.parents().iter().map(ToString::to_string));
        writer.authority("authority", &self.authority);
        writer.finish()
    }

    /// Reads one canonical record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when `bytes` are not one canonical `TetherResolution`
    /// body.
    pub fn decode(location: &str, bytes: &[u8]) -> HistoryResult<Self> {
        let mut reader = BodyReader::body(location, bytes)?;
        let id_text = reader.text("id")?;
        let id = read_identity::<TetherResolutionId>(&reader, "id", &id_text)?;
        let subject_text = reader.text("subject")?;
        let subject = read_identity::<RitualRevisionId>(&reader, "subject", &subject_text)?;

        let rendered = reader.list("parents")?;
        let parents_location = reader.member_location("parents");
        let mut parents = Vec::with_capacity(rendered.len());
        for text in &rendered {
            parents.push(read_identity::<RitualRevisionId>(&reader, "parents", text)?);
        }
        let parents = ParentSet::from_canonical(parents_location, parents)?;

        let authority = read_authority(&mut reader, "authority")?;
        reader.finish()?;
        Ok(Self::new(id, subject, parents, authority))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_error::HistoryErrorKind;
    use crate::history_fixture as fixture;
    use crate::history_fixture::NARROW_AUTHORITY;

    fn encoded(tether: &TetherResolution) -> String {
        String::from_utf8(tether.to_canonical_bytes().expect("encodes")).expect("UTF-8")
    }

    #[test]
    fn a_tether_body_is_pinned_to_exactly_these_bytes() {
        let record = fixture::tether(20, 12, &[11]);

        assert_eq!(
            encoded(&record),
            format!(
                concat!(
                    "{{{authority},",
                    r#""id":"tether_resolution:01920000-0000-7000-8000-000000000014","#,
                    r#""parents":["ritual_revision:01920000-0000-7000-8000-00000000000b"],"#,
                    r#""schema":1,"#,
                    r#""subject":"ritual_revision:01920000-0000-7000-8000-00000000000c"}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        assert_eq!(
            TetherResolution::decode("t", encoded(&record).as_bytes()).expect("reads back"),
            record
        );
        assert_eq!(record.subject(), fixture::identity_at(12));
        assert_eq!(record.parents(), [fixture::identity_at(11)]);
        assert_eq!(record.id(), fixture::identity_at::<TetherResolutionId>(20));
        assert_eq!(record.authority(), &fixture::authority());
    }

    /// Tethering changes ancestry authority only. The record has no place to
    /// mention a Bloodline, a Scion, a component, or a frontier.
    #[test]
    fn the_record_carries_nothing_about_selection() {
        let bytes = encoded(&fixture::tether(20, 12, &[11]));
        for absent in [
            "bloodline",
            "scion",
            "component",
            "observed_frontier",
            "tethered",
        ] {
            assert!(
                !bytes.contains(absent),
                "a tether must not carry '{absent}': {bytes}"
            );
        }
    }

    #[test]
    fn a_tether_asserts_a_canonical_non_empty_parent_set() {
        let composed = fixture::tether(20, 12, &[11, 10]);
        let bytes = encoded(&composed);
        assert!(
            bytes.contains(concat!(
                r#""parents":["ritual_revision:01920000-0000-7000-8000-00000000000a","#,
                r#""ritual_revision:01920000-0000-7000-8000-00000000000b"]"#
            )),
            "{bytes}"
        );

        let empty = encoded(&fixture::tether(20, 12, &[11])).replace(
            r#"["ritual_revision:01920000-0000-7000-8000-00000000000b"]"#,
            "[]",
        );
        assert_eq!(
            TetherResolution::decode("t", empty.as_bytes())
                .expect_err("a tether asserting nothing is not a tether")
                .kind(),
            &HistoryErrorKind::EmptyParentSet
        );
    }

    #[test]
    fn a_body_that_is_not_one_canonical_tether_fails_closed() {
        let good = encoded(&fixture::tether(20, 12, &[11]));
        let cases = [
            (
                r#""subject":"ritual_revision:"#,
                r#""subject":"grimoire:"#,
                "record_kind_mismatch",
            ),
            (
                r#""parents":["ritual_revision:"#,
                r#""parents":["bloodline:"#,
                "record_kind_mismatch",
            ),
            (
                r#""id":"tether_resolution:"#,
                r#""id":"bloodline:"#,
                "record_kind_mismatch",
            ),
            (
                r#""id":"tether_resolution:"#,
                r#""bloodline":"x","id":"tether_resolution:"#,
                "unknown_record_member",
            ),
        ];
        for (from, to, code) in cases {
            let corrupted = good.replace(from, to);
            assert_ne!(corrupted, good, "the case rewrites something: {from}");
            assert_eq!(
                TetherResolution::decode("t", corrupted.as_bytes())
                    .expect_err("not one canonical tether body")
                    .code(),
                code,
                "for {from}"
            );
        }
    }
}
