//! The `BloodlineAdvance`: one immutable selection event against one exactly
//! observed frontier.
//!
//! > **Advance is an immutable selection event against an exact observed
//! > Bloodline frontier.**
//!
//! Bloodline history is sparse. An advance records one authority decision —
//! select this exact revision as a maintained continuation, given this exact
//! selection frontier — and does not classify every revision on the ancestry
//! path as a Bloodline member. The authoring DAG already records how the target
//! descended; the selection observation records only the decision.
//!
//! `observed_frontier` is semantically a set, persisted as a sorted,
//! duplicate-free array of `BloodlineAdvanceId`s. Ordering therefore carries no
//! selection meaning; sorting exists only to make the encoding deterministic,
//! and a forged non-canonical array fails closed on read as well as on
//! construction (`history-authority-record-shape-sketch.md` §8, §16.11).
//!
//! The first selection uses the same record shape with an empty frontier. No
//! special root/initial variant exists, and no `first`/`ordinary`/
//! `reconciliation` discriminator is persisted: the observed frontier and
//! ordinary semantic validation already distinguish those situations. No
//! redundant `GrimoireId` is persisted either — the Bloodline identifies its
//! Grimoire, and validation checks the target through that relation.

use crate::history_error::{HistoryError, HistoryErrorKind, HistoryResult};
use crate::record_body::{
    BloodlineAdvanceId, BloodlineId, BodyReader, BodyWriter, RitualRevisionId, canonical_order,
    read_authority, read_identity, strictly_ascending,
};
use giwri_domain::{AuthorityContext, DigestDomain};

/// The exact Bloodline frontier one selection acted against.
///
/// An empty frontier is the first selection, and is valid rather than special.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedFrontier(Vec<BloodlineAdvanceId>);

impl ObservedFrontier {
    /// The frontier a first selection observes.
    #[must_use]
    pub const fn first_selection() -> Self {
        Self(Vec::new())
    }

    /// Observes a frontier, putting it into canonical order.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::FrontierNotCanonical`] when one advance is
    /// named twice.
    pub fn observe(
        location: impl Into<String>,
        advances: Vec<BloodlineAdvanceId>,
    ) -> HistoryResult<Self> {
        Self::from_canonical(location, canonical_order(advances))
    }

    /// Adopts a frontier exactly as it was persisted, refusing a non-canonical
    /// array rather than quietly reordering one.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::FrontierNotCanonical`] when the array is not
    /// strictly ascending.
    pub fn from_canonical(
        location: impl Into<String>,
        advances: Vec<BloodlineAdvanceId>,
    ) -> HistoryResult<Self> {
        if strictly_ascending(&advances) {
            Ok(Self(advances))
        } else {
            Err(HistoryError::new(
                location,
                HistoryErrorKind::FrontierNotCanonical,
            ))
        }
    }

    #[must_use]
    pub fn as_slice(&self) -> &[BloodlineAdvanceId] {
        &self.0
    }

    /// Whether this is a first selection.
    #[must_use]
    pub fn is_first_selection(&self) -> bool {
        self.0.is_empty()
    }
}

/// One Bloodline selection authority observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BloodlineAdvance {
    id: BloodlineAdvanceId,
    bloodline: BloodlineId,
    target: RitualRevisionId,
    observed_frontier: ObservedFrontier,
    authority: AuthorityContext,
}

impl BloodlineAdvance {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::HistoryBloodlineAdvance;

    #[must_use]
    pub const fn new(
        id: BloodlineAdvanceId,
        bloodline: BloodlineId,
        target: RitualRevisionId,
        observed_frontier: ObservedFrontier,
        authority: AuthorityContext,
    ) -> Self {
        Self {
            id,
            bloodline,
            target,
            observed_frontier,
            authority,
        }
    }

    #[must_use]
    pub const fn id(&self) -> BloodlineAdvanceId {
        self.id
    }

    #[must_use]
    pub const fn bloodline(&self) -> BloodlineId {
        self.bloodline
    }

    #[must_use]
    pub const fn target(&self) -> RitualRevisionId {
        self.target
    }

    #[must_use]
    pub const fn observed_frontier(&self) -> &ObservedFrontier {
        &self.observed_frontier
    }

    #[must_use]
    // clone-accepted: the authority accessor and the record-body opening (doc, location, BodyWriter::body, id member) are the same in every history record; each body lists its members in one place so a frozen encoding is read whole, and a BodyWriter::record(id) opener would leave the doc and accessor parallel while splitting the encoding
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
        writer.text("bloodline", self.bloodline.to_string());
        writer.text("target", self.target.to_string());
        writer.list(
            "observed_frontier",
            self.observed_frontier
                .as_slice()
                .iter()
                .map(ToString::to_string),
        );
        writer.authority("authority", &self.authority);
        writer.finish()
    }

    /// Reads one canonical record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when `bytes` are not one canonical `BloodlineAdvance`
    /// body.
    pub fn decode(location: &str, bytes: &[u8]) -> HistoryResult<Self> {
        let mut reader = BodyReader::body(location, bytes)?;
        let id_text = reader.text("id")?;
        let id = read_identity::<BloodlineAdvanceId>(&reader, "id", &id_text)?;
        let bloodline_text = reader.text("bloodline")?;
        let bloodline = read_identity::<BloodlineId>(&reader, "bloodline", &bloodline_text)?;
        let target_text = reader.text("target")?;
        let target = read_identity::<RitualRevisionId>(&reader, "target", &target_text)?;

        let rendered = reader.list("observed_frontier")?;
        let frontier_location = reader.member_location("observed_frontier");
        let mut advances = Vec::with_capacity(rendered.len());
        for text in &rendered {
            advances.push(read_identity::<BloodlineAdvanceId>(
                &reader,
                "observed_frontier",
                text,
            )?);
        }
        let observed_frontier = ObservedFrontier::from_canonical(frontier_location, advances)?;

        let authority = read_authority(&mut reader, "authority")?;
        reader.finish()?;
        Ok(Self::new(
            id,
            bloodline,
            target,
            observed_frontier,
            authority,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_fixture as fixture;
    use crate::history_fixture::NARROW_AUTHORITY;
    use crate::record_body::BloodlineId;

    fn encoded(advance: &BloodlineAdvance) -> String {
        String::from_utf8(advance.to_canonical_bytes().expect("encodes")).expect("UTF-8")
    }

    /// The first selection uses the ordinary record shape with an empty
    /// frontier; no special initial variant exists.
    #[test]
    fn a_first_selection_body_is_pinned_to_exactly_these_bytes() {
        let bloodline = fixture::identity_at::<BloodlineId>(30);
        let record = fixture::advance(40, bloodline, 10, &[]);

        assert_eq!(
            encoded(&record),
            format!(
                concat!(
                    "{{{authority},",
                    r#""bloodline":"bloodline:01920000-0000-7000-8000-00000000001e","#,
                    r#""id":"bloodline_advance:01920000-0000-7000-8000-000000000028","#,
                    r#""observed_frontier":[],"schema":1,"#,
                    r#""target":"ritual_revision:01920000-0000-7000-8000-00000000000a"}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        assert!(record.observed_frontier().is_first_selection());
        assert_eq!(
            ObservedFrontier::first_selection(),
            *record.observed_frontier()
        );
        assert_eq!(
            BloodlineAdvance::decode("a", encoded(&record).as_bytes()).expect("reads back"),
            record
        );
        assert_eq!(record.bloodline(), bloodline);
        assert_eq!(record.target(), fixture::identity_at(10));
        assert_eq!(record.authority(), &fixture::authority());
    }

    #[test]
    fn an_ordinary_advance_body_is_pinned_to_exactly_these_bytes() {
        let bloodline = fixture::identity_at::<BloodlineId>(30);
        let record = fixture::advance(41, bloodline, 11, &[40]);

        assert_eq!(
            encoded(&record),
            format!(
                concat!(
                    "{{{authority},",
                    r#""bloodline":"bloodline:01920000-0000-7000-8000-00000000001e","#,
                    r#""id":"bloodline_advance:01920000-0000-7000-8000-000000000029","#,
                    r#""observed_frontier":"#,
                    r#"["bloodline_advance:01920000-0000-7000-8000-000000000028"],"#,
                    r#""schema":1,"#,
                    r#""target":"ritual_revision:01920000-0000-7000-8000-00000000000b"}}"#
                ),
                authority = NARROW_AUTHORITY
            )
        );
        assert!(!record.observed_frontier().is_first_selection());
        assert_eq!(record.id(), fixture::identity_at(41));
    }

    /// No redundant Grimoire, and no advance-kind discriminator: the observed
    /// frontier and ordinary validation already distinguish first, ordinary, and
    /// reconciliation selections.
    #[test]
    fn the_record_carries_no_redundant_grimoire_and_no_kind_discriminator() {
        let bytes = encoded(&fixture::advance(
            41,
            fixture::identity_at::<BloodlineId>(30),
            11,
            &[40],
        ));
        for absent in ["grimoire", "advance_kind", "reconciliation", "\"first\""] {
            assert!(
                !bytes.contains(absent),
                "an advance must not carry '{absent}': {bytes}"
            );
        }
    }

    #[test]
    fn an_observed_frontier_is_persisted_as_a_canonical_set() {
        let bloodline = fixture::identity_at::<BloodlineId>(30);
        // Authored in the order the operator happened to name them.
        let reconciliation = fixture::advance(42, bloodline, 13, &[41, 40]);
        let bytes = encoded(&reconciliation);
        assert!(
            bytes.contains(concat!(
                r#""observed_frontier":["#,
                r#""bloodline_advance:01920000-0000-7000-8000-000000000028","#,
                r#""bloodline_advance:01920000-0000-7000-8000-000000000029"]"#
            )),
            "order carries no selection meaning, so it is sorted: {bytes}"
        );

        assert_eq!(
            ObservedFrontier::observe(
                "here",
                vec![fixture::identity_at(40), fixture::identity_at(40)]
            )
            .expect_err("an advance is observed once")
            .kind(),
            &HistoryErrorKind::FrontierNotCanonical
        );
        assert_eq!(
            ObservedFrontier::observe("here", Vec::new())
                .expect("an empty frontier is the first selection")
                .as_slice(),
            ObservedFrontier::first_selection().as_slice()
        );

        // Canonicality is checked on read as well as on construction.
        let unsorted = bytes.replace(
            concat!(
                r#""bloodline_advance:01920000-0000-7000-8000-000000000028","#,
                r#""bloodline_advance:01920000-0000-7000-8000-000000000029""#
            ),
            concat!(
                r#""bloodline_advance:01920000-0000-7000-8000-000000000029","#,
                r#""bloodline_advance:01920000-0000-7000-8000-000000000028""#
            ),
        );
        assert_ne!(unsorted, bytes);
        assert_eq!(
            BloodlineAdvance::decode("a", unsorted.as_bytes())
                .expect_err("a persisted set has one spelling")
                .code(),
            "frontier_not_canonical"
        );
    }

    #[test]
    fn a_body_that_is_not_one_canonical_advance_fails_closed() {
        let good = encoded(&fixture::advance(
            41,
            fixture::identity_at::<BloodlineId>(30),
            11,
            &[40],
        ));
        let cases = [
            (
                r#""bloodline":"bloodline:"#,
                r#""bloodline":"grimoire:"#,
                "record_kind_mismatch",
            ),
            (
                r#""target":"ritual_revision:"#,
                r#""target":"bloodline:"#,
                "record_kind_mismatch",
            ),
            (
                r#""observed_frontier":["bloodline_advance:"#,
                r#""observed_frontier":["ritual_revision:"#,
                "record_kind_mismatch",
            ),
            (
                r#""id":"bloodline_advance:"#,
                r#""id":"tether_resolution:"#,
                "record_kind_mismatch",
            ),
            (
                r#""id":"bloodline_advance:"#,
                r#""grimoire":"x","id":"bloodline_advance:"#,
                "unknown_record_member",
            ),
            (
                r#""observed_frontier""#,
                r#""observed""#,
                "missing_record_member",
            ),
        ];
        for (from, to, code) in cases {
            let corrupted = good.replace(from, to);
            assert_ne!(corrupted, good, "the case rewrites something: {from}");
            assert_eq!(
                BloodlineAdvance::decode("a", corrupted.as_bytes())
                    .expect_err("not one canonical advance body")
                    .code(),
                code,
                "for {from}"
            );
        }
    }
}
