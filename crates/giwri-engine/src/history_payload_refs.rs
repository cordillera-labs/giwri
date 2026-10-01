//! Direct CAS edges carried by GIWRI's frozen history record families.
//!
//! This is deliberately only the edge adapter: it does not recurse through
//! referenced values or treat identity digests as stored-payload references.
//! The exhaustive match makes a newly added history family an explicit review
//! point for reclamation reachability.

use giwri_domain::ContentDigest;
use giwri_history::HistoryRecord;

/// Returns each content payload directly referenced by a history record.
///
/// A `RitualRevision` retains its authored document snapshot. Its normalized
/// domain digests are identity evidence, not pointers to CAS payloads, and its
/// source evidence is opaque descriptive text. The other history families
/// refer only to history identities and inline authority data.
#[must_use]
pub(crate) fn direct_content_references(record: &HistoryRecord) -> Vec<ContentDigest> {
    match record {
        HistoryRecord::RitualRevision(revision) => vec![revision.document_snapshot()],
        HistoryRecord::Grimoire(_)
        | HistoryRecord::TetherResolution(_)
        | HistoryRecord::Bloodline(_)
        | HistoryRecord::BloodlineAdvance(_)
        | HistoryRecord::GrimoireDerivation(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{
        Assurance, AuthorityContext, ClockQuality, DigestDomain, Interface, InvocationCause,
        ObservationTimestamp, PrincipalRef, PrincipalUse, ProjectId, SelectionSource,
    };
    use giwri_grammar::SchemaVersion;
    use giwri_history::{
        Ancestry, Bloodline, BloodlineAdvance, BloodlineId, Grimoire, GrimoireDerivation,
        GrimoireId, HistoryIdentity, HistoryName, NormalizedDomains, ObservedFrontier, ParentSet,
        RitualRevision, RitualRevisionId, TetherResolution,
    };

    fn authority() -> AuthorityContext {
        AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalUse::new(
                PrincipalRef::unknown(),
                SelectionSource::Unknown,
                Assurance::Asserted,
            ),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
            ProjectId::generate(),
        )
    }

    fn digest(domain: DigestDomain, bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(domain, bytes)
    }

    fn revision() -> RitualRevision {
        let normalized = NormalizedDomains::new(
            "test",
            digest(DigestDomain::NormalizedDefinition, b"normalized ritual"),
            Some(digest(
                DigestDomain::NormalizedFaultOverlay,
                b"normalized fault overlay",
            )),
            Some(digest(
                DigestDomain::NormalizedRunMetadata,
                b"normalized run metadata",
            )),
        )
        .expect("normalized digests use their identity domains");
        RitualRevision::new(
            RitualRevisionId::generate(),
            GrimoireId::generate(),
            Ancestry::Root,
            digest(DigestDomain::DefinitionText, b"authored document"),
            normalized,
            SchemaVersion::new("0.1.0").expect("schema is valid"),
            authority(),
            None,
            None,
        )
        .expect("document digest is in the definition-text domain")
    }

    #[test]
    fn history_records_expose_only_the_ritual_revision_document_snapshot() {
        let revision = revision();
        let snapshot = revision.document_snapshot();
        let grimoire_id = revision.grimoire();
        let revision_id = revision.id();
        let no_payload_records = [
            HistoryRecord::Grimoire(Grimoire::new(
                grimoire_id,
                authority(),
                Some(HistoryName::new("test", "label").expect("name is valid")),
            )),
            HistoryRecord::TetherResolution(TetherResolution::new(
                giwri_history::TetherResolutionId::generate(),
                revision_id,
                ParentSet::assert("test", vec![RitualRevisionId::generate()])
                    .expect("parent set is nonempty"),
                authority(),
            )),
            HistoryRecord::Bloodline(Bloodline::new(
                BloodlineId::generate(),
                grimoire_id,
                HistoryName::new("test", "stable").expect("name is valid"),
                authority(),
            )),
            HistoryRecord::BloodlineAdvance(BloodlineAdvance::new(
                giwri_history::BloodlineAdvanceId::generate(),
                BloodlineId::generate(),
                revision_id,
                ObservedFrontier::first_selection(),
                authority(),
            )),
            HistoryRecord::GrimoireDerivation(GrimoireDerivation::new(
                giwri_history::GrimoireDerivationId::generate(),
                revision_id,
                RitualRevisionId::generate(),
                authority(),
            )),
        ];

        assert_eq!(
            direct_content_references(&HistoryRecord::RitualRevision(revision)),
            vec![snapshot]
        );
        for record in no_payload_records {
            assert!(direct_content_references(&record).is_empty(), "{record:?}");
        }
    }

    #[test]
    fn normalized_identity_digests_are_not_direct_payload_references() {
        let revision = revision();
        let normalized = revision.normalized();

        assert_ne!(normalized.ritual(), revision.document_snapshot());
        assert!(
            direct_content_references(&HistoryRecord::RitualRevision(revision))
                .iter()
                .all(|reference| reference.domain() == DigestDomain::DefinitionText)
        );
    }
}
