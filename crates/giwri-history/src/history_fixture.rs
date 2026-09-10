//! Deterministic history fixtures shared by this crate's tests.
//!
//! Every identity here is derived from a small integer rather than generated, so
//! a pinned canonical byte fixture stays byte-identical from run to run and a
//! change to the encoding shows up as a failing pin rather than as a quietly
//! different digest.

use crate::advance::{BloodlineAdvance, ObservedFrontier};
use crate::bloodline::Bloodline;
use crate::derivation::GrimoireDerivation;
use crate::grimoire::Grimoire;
use crate::record_body::{
    AuthorshipEvidence, BloodlineAdvanceId, BloodlineId, GrimoireDerivationId, GrimoireId,
    HistoryIdentity, HistoryName, RitualRevisionId, SourceEvidence, TetherResolutionId,
};
use crate::ritual_revision::{Ancestry, NormalizedDomains, ParentSet, RitualRevision};
use crate::tether::TetherResolution;
use giwri_definition::SchemaVersion;
use giwri_domain::{
    ActivationId, Assurance, AuthorityContext, ClockQuality, ContentDigest, DigestDomain,
    ExecutorInstanceId, GraphInstanceId, Interface, InvocationCause, ObservationTimestamp,
    OperationMessage, PrincipalId, PrincipalKind, PrincipalRef, PrincipalUse, ProjectId, RecordId,
    SelectionSource, WakingId,
};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use uuid::Uuid;

/// A version 7 UUID chosen by index rather than by clock.
pub(crate) fn uuid_at(index: u64) -> Uuid {
    format!("01920000-0000-7000-8000-{index:012x}")
        .parse()
        .expect("the fixture spells a version 7 UUID")
}

/// The typed identity of one record family at `index`.
pub(crate) fn identity_at<T: HistoryIdentity>(index: u64) -> T {
    T::adopt(
        "fixture",
        RecordId::new(T::KIND, uuid_at(index)).expect("the fixture spells a version 7 UUID"),
    )
    .expect("the identity is built for its own family")
}

/// The project every fixture observation is attributed to. Fixed rather than
/// minted, for the same reason every other fixture identity is: a pinned
/// canonical body must stay byte-identical from run to run.
pub(crate) fn project() -> ProjectId {
    ProjectId::from_uuid(uuid_at(0x9100)).expect("the fixture spells a version 7 UUID")
}

/// The narrowest authority context: no executor, no message.
pub(crate) fn authority() -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        PrincipalUse::new(
            PrincipalRef::new(
                PrincipalKind::Human,
                Some(PrincipalId::new("H7").expect("a well-formed principal identity")),
                Some("alex".to_owned()),
            ),
            SelectionSource::ConfiguredDefault,
            Assurance::Asserted,
        ),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        project(),
    )
}

/// An authority context exercising every optional dimension at once.
pub(crate) fn rich_authority() -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::new(-1_000, ClockQuality::Unknown),
        PrincipalUse::new(
            PrincipalRef::new(PrincipalKind::Agent, None, None),
            SelectionSource::InvocationOverride,
            Assurance::Authenticated,
        ),
        InvocationCause::Workflow {
            graph_instance: GraphInstanceId::from_uuid(uuid_at(0x9001)).expect("a version 7 UUID"),
            activation: ActivationId::from_uuid(uuid_at(0x9002)).expect("a version 7 UUID"),
            waking: WakingId::from_uuid(uuid_at(0x9003)).expect("a version 7 UUID"),
        },
        project(),
    )
    .with_executor(Some(
        ExecutorInstanceId::from_uuid(uuid_at(0x9004)).expect("a version 7 UUID"),
    ))
    .with_message(Some(
        OperationMessage::new("before the\tdependency\nupgrade").expect("recordable text"),
    ))
}

pub(crate) fn name(text: &str) -> HistoryName {
    HistoryName::new("fixture", text).expect("recordable text")
}

pub(crate) fn digest_of(domain: DigestDomain, text: &str) -> ContentDigest {
    ContentDigest::compute(domain, text.as_bytes())
}

pub(crate) fn schema() -> SchemaVersion {
    SchemaVersion::new("0.1.0").expect("a well-formed schema version")
}

/// The narrowest normalized domains: a ritual digest and nothing else.
pub(crate) fn normalized(text: &str) -> NormalizedDomains {
    NormalizedDomains::new(
        "fixture",
        digest_of(DigestDomain::NormalizedDefinition, text),
        None,
        None,
    )
    .expect("each digest is taken in its own domain")
}

/// Normalized domains carrying both optional domains as well.
pub(crate) fn rich_normalized(text: &str) -> NormalizedDomains {
    NormalizedDomains::new(
        "fixture",
        digest_of(DigestDomain::NormalizedDefinition, text),
        Some(digest_of(DigestDomain::NormalizedFaultOverlay, text)),
        Some(digest_of(DigestDomain::NormalizedRunMetadata, text)),
    )
    .expect("each digest is taken in its own domain")
}

pub(crate) fn grimoire(index: u64) -> Grimoire {
    Grimoire::new(identity_at(index), authority(), Some(name("review")))
}

/// One revision, with everything optional omitted.
pub(crate) fn revision(index: u64, grimoire: GrimoireId, ancestry: Ancestry) -> RitualRevision {
    let id: RitualRevisionId = identity_at(index);
    RitualRevision::new(
        id,
        grimoire,
        ancestry,
        digest_of(DigestDomain::DefinitionText, &format!("document {index}")),
        normalized(&format!("normalized {index}")),
        schema(),
        authority(),
        None,
        None,
    )
    .expect("the snapshot is taken in the definition-text domain")
}

pub(crate) fn root(index: u64, grimoire: GrimoireId) -> RitualRevision {
    revision(index, grimoire, Ancestry::Root)
}

pub(crate) fn unresolved(index: u64, grimoire: GrimoireId) -> RitualRevision {
    revision(index, grimoire, Ancestry::Unresolved)
}

pub(crate) fn child(index: u64, grimoire: GrimoireId, parents: &[u64]) -> RitualRevision {
    revision(index, grimoire, parents_of(parents))
}

pub(crate) fn parents_of(indices: &[u64]) -> Ancestry {
    Ancestry::Parents(
        ParentSet::assert(
            "fixture",
            indices
                .iter()
                .map(|index| identity_at::<RitualRevisionId>(*index))
                .collect(),
        )
        .expect("a non-empty set of distinct parents"),
    )
}

pub(crate) fn bloodline(index: u64, grimoire: GrimoireId, label: &str) -> Bloodline {
    Bloodline::new(identity_at(index), grimoire, name(label), authority())
}

pub(crate) fn advance(
    index: u64,
    bloodline: BloodlineId,
    target: u64,
    frontier: &[u64],
) -> BloodlineAdvance {
    BloodlineAdvance::new(
        identity_at(index),
        bloodline,
        identity_at::<RitualRevisionId>(target),
        ObservedFrontier::observe(
            "fixture",
            frontier
                .iter()
                .map(|index| identity_at::<BloodlineAdvanceId>(*index))
                .collect(),
        )
        .expect("a set of distinct advances"),
        authority(),
    )
}

pub(crate) fn tether(index: u64, subject: u64, parents: &[u64]) -> TetherResolution {
    TetherResolution::new(
        identity_at::<TetherResolutionId>(index),
        identity_at::<RitualRevisionId>(subject),
        ParentSet::assert(
            "fixture",
            parents
                .iter()
                .map(|index| identity_at::<RitualRevisionId>(*index))
                .collect(),
        )
        .expect("a non-empty set of distinct parents"),
        authority(),
    )
}

pub(crate) fn derivation(index: u64, source: u64, destination: u64) -> GrimoireDerivation {
    GrimoireDerivation::new(
        identity_at::<GrimoireDerivationId>(index),
        identity_at::<RitualRevisionId>(source),
        identity_at::<RitualRevisionId>(destination),
        authority(),
    )
}

pub(crate) fn authorship() -> AuthorshipEvidence {
    AuthorshipEvidence::new(
        PrincipalRef::new(
            PrincipalKind::Agent,
            Some(PrincipalId::new("A3").expect("a well-formed principal identity")),
            Some("codex".to_owned()),
        ),
        Assurance::Authenticated,
    )
}

pub(crate) fn source() -> SourceEvidence {
    SourceEvidence::new(name("imported from an external archive"))
}

/// An in-memory content store and registry, which the conformance suites already
/// hold to the same contract the durable adapters meet.
pub(crate) fn memory_store() -> (
    ContentStore<AssumedDurable<MemoryObjectStore>>,
    MemoryRecordRegistry,
) {
    (
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
        MemoryRecordRegistry::new(),
    )
}

/// The narrow authority envelope exactly as it is persisted, so a family's
/// pinned byte fixture states its own members without restating the envelope
/// six times.
pub(crate) const NARROW_AUTHORITY: &str = concat!(
    r#""authority":{"invocation":{"cause":"direct","interface":"cli"},"#,
    r#""principal":{"assurance":"asserted","principal":{"kind":"human","#,
    r#""label":"alex","stable_id":"H7"},"selection_source":"configured_default"},"#,
    r#""project":"01920000-0000-7000-8000-000000009100","#,
    r#""timestamp":{"clock":"synchronized","utc_ms":1724700000000}}"#
);

/// The rendering of the identity at `index` in one record family.
pub(crate) fn rendered<T: HistoryIdentity + std::fmt::Display>(index: u64) -> String {
    identity_at::<T>(index).to_string()
}
