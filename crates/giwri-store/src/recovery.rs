//! Reopening a store after an interruption, and saying what survived.
//!
//! > **For every injected interruption, recovered state must be either one of
//! > the explicitly valid partial states, or a correctly surfaced
//! > storage/integrity failure. It must never silently become a different
//! > successful history.**
//!
//! Two things live here, and the split between them is the point.
//!
//! [`verify`] is the ordinary trusted verifier. It establishes what is true of
//! the durable state on its own terms: every admission's record body is present
//! in the content store and verifies under the identity that names it, the
//! namespaces it walked were enumerated completely, and everything the walk
//! could not trust is reported with the same typed kind an ordinary read would
//! have reported. It is an orchestrator over the primitives ordinary reads
//! already use — [`ContentStore::load`], `stored_identities`,
//! [`RecordRegistry::enumerate`] — and it owns no digest implementation, no
//! decoder, no key-matching rule, and no validator of its own. What it adds to
//! an ordinary read is coverage and error collection: it continues past an
//! independent per-object failure and reports every fault it found, where a
//! lookup would have returned the first.
//!
//! [`RecoveryState`] is the second half, and it needs something `verify` cannot
//! know. A store cannot tell, by inspection alone, whether two admissions were
//! a semantically atomic group or two independent observations that happen to
//! be related, and it cannot tell whether an operation whose acknowledgement
//! nobody received had crossed its barrier. Those are claims about what was
//! promised, so the caller states them as a [`Promised`] and classification
//! answers against them. That is the identity-based recovery the durability
//! contract asks for: *no acknowledgement is not evidence of non-completion*,
//! so recovery re-asks the durable identities rather than inferring an outcome
//! from an interrupted call.
//!
//! ## What residue is, and why it is not verified
//!
//! A content object that no admission names is unreachable residue. It is a
//! valid recovered state — an interrupted insertion may leave it, and Preserve
//! completing without the Record that would have named it is exactly the state
//! the ordering law permits. `verify` counts residue and never treats it as a
//! fault.
//!
//! It does not verify residue, and that is deliberate rather than an oversight.
//! Verifying a stored object under its content identity requires knowing which
//! content identity named it, and the substrate maps logical identity to
//! physical identity in one direction only: a physical name is a placement
//! convenience that carries no semantics and that nothing parses back. Residue
//! is also, by definition, content that no acknowledgement promised to anybody.
//! The values something *did* promise reach the walk two ways — as the record
//! bodies of admissions, and as [`Promised::acknowledged_content`] — and both
//! are loaded and verified through the one trusted read.
//!
//! ## Fail closed
//!
//! Where the recovered state is one the durability contract calls invalid, this
//! module reports [`RecoveryState::IntegrityFailure`] and stops. It never
//! repairs, never selects a plausible answer by recency, and never re-reads a
//! missing object as an observation that was not recorded.

use crate::content::{ContentStore, physical_identity};
use crate::local_objects::LocalObjectStore;
use crate::memory_objects::MemoryObjectStore;
use crate::object_store::PhysicalObjectStore;
use crate::record_registry::{RecordRegistry, RegisteredRecord};
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, RecordId, StorageObjectId};
use std::collections::BTreeSet;
use std::fmt;

/// A physical adapter that can name everything it holds.
///
/// Complete enumeration is itself an invariant: an exhaustive walk may only
/// claim to have checked a namespace if it was told what the namespace
/// contains, and an adapter that cannot say must fail rather than report a
/// store it never saw. Both landed adapters already own exactly this operation;
/// this trait is the seam that lets a backend-neutral verifier reach it, not a
/// second implementation of it.
pub trait EnumeratesContent {
    /// Every physical identity the adapter holds, in identity order.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own enumeration failure. An entry the adapter
    /// cannot read, or a name its layout does not define, stops the walk rather
    /// than being skipped.
    fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>>;
}

impl EnumeratesContent for LocalObjectStore {
    fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>> {
        Self::stored_identities(self)
    }
}

impl EnumeratesContent for MemoryObjectStore {
    fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>> {
        Ok(Self::stored_identities(self))
    }
}

/// What one exhaustive walk of a reopened store found.
///
/// The report distinguishes three states rather than two, because a successful
/// check, a check that found a fault, and a walk that could not see the whole
/// namespace are three different answers. A report whose enumeration did not
/// complete is never clean, however few faults it managed to find.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    findings: Vec<StoreError>,
    admissions_verified: usize,
    objects_enumerated: usize,
    residue: Vec<StorageObjectId>,
    content_enumerated: bool,
    authority_enumerated: bool,
}

impl VerificationReport {
    /// Every fault the walk found, in the order it found them.
    ///
    /// The kinds are the crate's ordinary kinds. A record body an admission
    /// names but the content store cannot provide is
    /// [`StoreErrorKind::MissingContent`] here for the same reason an ordinary
    /// read would call it that, so one integrity taxonomy serves both.
    #[must_use]
    pub fn findings(&self) -> &[StoreError] {
        &self.findings
    }

    /// Whether the walk saw every namespace whole and found nothing wrong.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty() && self.enumeration_complete()
    }

    /// Whether both namespaces were enumerated completely.
    #[must_use]
    pub const fn enumeration_complete(&self) -> bool {
        self.content_enumerated && self.authority_enumerated
    }

    /// How many admissions had their record body loaded and verified.
    #[must_use]
    pub const fn admissions_verified(&self) -> usize {
        self.admissions_verified
    }

    /// How many physical objects the content walk saw.
    #[must_use]
    pub const fn objects_enumerated(&self) -> usize {
        self.objects_enumerated
    }

    /// The stored objects no admission names.
    ///
    /// Valid unreachable residue, and reclaimable. It is reported rather than
    /// treated as a fault, and is empty whenever either walk failed, because a
    /// walk that did not complete cannot say what is unreferenced.
    #[must_use]
    pub fn residue(&self) -> &[StorageObjectId] {
        &self.residue
    }
}

impl fmt::Display for VerificationReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let summary = format!(
            "{} admissions verified, {} objects enumerated, {} unreachable",
            self.admissions_verified,
            self.objects_enumerated,
            self.residue.len()
        );
        writeln!(f, "{summary}")?;
        if !self.content_enumerated {
            writeln!(f, "INCOMPLETE the content namespace was not enumerated")?;
        }
        if !self.authority_enumerated {
            writeln!(f, "INCOMPLETE the authority namespace was not enumerated")?;
        }
        for finding in &self.findings {
            writeln!(f, "FAULT    {finding}")?;
        }
        Ok(())
    }
}

/// The trusted reads exhaustive verification composes, with the backend types
/// erased.
///
/// The walk itself is deliberately not generic. A generic walk would be
/// recompiled for every pair of adapters it is ever run against, and each copy
/// would only execute the arms that pair happened to reach — the same reason
/// the object-store conformance suite erases its adapter before its cases
/// begin. Erasing here keeps one body, so a walk arm nothing exercises is
/// visibly unexercised rather than hidden behind a copy that did reach it.
///
/// Neither trait adds an invariant. Each method forwards to the ordinary
/// primitive of the same name, which is where the invariant already lives.
trait VerifiableStore {
    /// The trusted content read: verifies bytes against the identity that
    /// named them before returning them.
    fn load(&self, digest: &ContentDigest) -> StoreResult<Vec<u8>>;

    /// The complete enumeration of the content namespace.
    fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>>;
}

impl<P: PhysicalObjectStore + EnumeratesContent> VerifiableStore for ContentStore<P> {
    fn load(&self, digest: &ContentDigest) -> StoreResult<Vec<u8>> {
        Self::load(self, digest)
    }

    fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>> {
        EnumeratesContent::stored_identities(self.physical_objects())
    }
}

/// The trusted authority reads, with the registry backend erased.
trait VerifiableAuthority {
    /// The complete enumeration of admitted authority.
    fn admissions(&self) -> StoreResult<Vec<RegisteredRecord>>;

    /// The admission one identity names, or `None` when it has none.
    fn admission(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>>;
}

impl<R: RecordRegistry> VerifiableAuthority for R {
    fn admissions(&self) -> StoreResult<Vec<RegisteredRecord>> {
        self.enumerate(None)
    }

    fn admission(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>> {
        self.lookup(id)
    }
}

/// Walks a reopened store exhaustively through the primitives ordinary reads
/// use, and reports everything it could not trust.
///
/// The walk is:
///
/// ```text
/// enumerate every admission
///     -> load its record body through the one trusted read
///     -> the load verifies the bytes against the identity that named them
/// enumerate every stored object
///     -> anything no admission names is unreachable residue
/// ```
///
/// An enumeration that fails is itself a finding: the walk records that the
/// namespace was not seen whole and refuses to claim coverage it does not have.
/// An independent per-object failure is collected and the walk carries on, so
/// one damaged body does not hide the next.
#[must_use]
pub fn verify<P, R>(content: &ContentStore<P>, registry: &R) -> VerificationReport
where
    P: PhysicalObjectStore + EnumeratesContent,
    R: RecordRegistry,
{
    walk(content, registry)
}

/// The one body of the exhaustive walk.
fn walk(content: &dyn VerifiableStore, authority: &dyn VerifiableAuthority) -> VerificationReport {
    let mut findings = Vec::new();
    let mut admissions_verified = 0;
    let mut named = BTreeSet::new();

    let authority_enumerated = match authority.admissions() {
        Ok(admissions) => {
            for record in &admissions {
                named.insert(physical_identity(&record.digest()));
                match content.load(&record.digest()) {
                    Ok(_) => admissions_verified += 1,
                    Err(fault) => findings.push(fault),
                }
            }
            true
        }
        Err(fault) => {
            findings.push(fault);
            false
        }
    };

    let (content_enumerated, objects_enumerated, residue) = match content.stored_identities() {
        Ok(stored) => {
            let count = stored.len();
            let residue: Vec<StorageObjectId> = stored
                .into_iter()
                .filter(|identity| !named.contains(identity))
                .collect();
            (true, count, residue)
        }
        Err(fault) => {
            findings.push(fault);
            (false, 0, Vec::new())
        }
    };

    VerificationReport {
        findings,
        admissions_verified,
        objects_enumerated,
        // Residue can only be named when both walks completed: without the
        // admissions there is nothing to be unreferenced by.
        residue: if authority_enumerated {
            residue
        } else {
            Vec::new()
        },
        content_enumerated,
        authority_enumerated,
    }
}

/// What an interrupted operation had promised before it was interrupted.
///
/// Recovery is identity-based, so the caller states the identities rather than
/// the outcome. A group is all-or-nothing; a lone attempted observation is a
/// group of one and can never be partially visible. Acknowledged values and
/// acknowledged admissions are the promises that must have survived: a returned
/// success is durable, and a recovered store that cannot honour one is a
/// durability failure rather than a history in which nothing happened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Promised {
    groups: Vec<Vec<RecordId>>,
    acknowledged_content: Vec<ContentDigest>,
    acknowledged_records: Vec<RegisteredRecord>,
}

impl Promised {
    /// A promise of nothing at all.
    #[must_use]
    pub fn nothing() -> Self {
        Self::default()
    }

    /// Adds a semantically atomic group: recovery must expose all of it or none
    /// of it.
    #[must_use]
    pub fn atomic_group(mut self, ids: &[RecordId]) -> Self {
        self.groups.push(ids.to_vec());
        self
    }

    /// Adds one independently meaningful observation the operation attempted.
    ///
    /// Its presence or absence is equally valid; what matters is that a store
    /// which holds it holds it whole.
    #[must_use]
    pub fn attempted(self, id: RecordId) -> Self {
        self.atomic_group(&[id])
    }

    /// Adds a content identity whose Preserve acknowledged successfully.
    #[must_use]
    pub fn acknowledged_content(mut self, digest: ContentDigest) -> Self {
        self.acknowledged_content.push(digest);
        self
    }

    /// Adds an admission whose finalization acknowledged successfully.
    #[must_use]
    pub fn acknowledged_record(mut self, record: RegisteredRecord) -> Self {
        self.acknowledged_records.push(record);
        self
    }
}

/// Which invalid recovered state was found.
///
/// Every variant is a state the durability contract calls invalid. None of them
/// is repairable by this layer, and none of them may be reinterpreted as a
/// successful history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IntegrityFailureKind {
    /// An admission names a record body the content store cannot provide.
    AdmissionBodyMissing,
    /// An admission's record body is present and is not the bytes its identity
    /// names.
    AdmissionBodyMismatched,
    /// Only part of a semantically atomic record group is visible.
    PartiallyVisibleGroup,
    /// A value whose Preserve acknowledged is gone, or no longer verifies.
    AcknowledgedContentLost,
    /// An admission whose finalization acknowledged is not in the recovered
    /// authority.
    AcknowledgedAdmissionLost,
    /// An acknowledged record identity now names a different record body.
    DivergentAdmission,
    /// A namespace could not be enumerated, so nothing about it can be claimed.
    IncompleteEnumeration,
    /// Storage could not answer at all, so the recovered state is unknown
    /// rather than valid.
    UnreadableStorage,
}

impl IntegrityFailureKind {
    /// Every invalid recovered state this layer distinguishes.
    pub const ALL: [Self; 8] = [
        Self::AdmissionBodyMissing,
        Self::AdmissionBodyMismatched,
        Self::PartiallyVisibleGroup,
        Self::AcknowledgedContentLost,
        Self::AcknowledgedAdmissionLost,
        Self::DivergentAdmission,
        Self::IncompleteEnumeration,
        Self::UnreadableStorage,
    ];

    /// The stable machine name of this failure.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AdmissionBodyMissing => "admission_body_missing",
            Self::AdmissionBodyMismatched => "admission_body_mismatched",
            Self::PartiallyVisibleGroup => "partially_visible_group",
            Self::AcknowledgedContentLost => "acknowledged_content_lost",
            Self::AcknowledgedAdmissionLost => "acknowledged_admission_lost",
            Self::DivergentAdmission => "divergent_admission",
            Self::IncompleteEnumeration => "incomplete_enumeration",
            Self::UnreadableStorage => "unreadable_storage",
        }
    }

    /// The failure one collected finding means.
    fn of(finding: &StoreError) -> Self {
        match finding.kind() {
            StoreErrorKind::MissingContent => Self::AdmissionBodyMissing,
            StoreErrorKind::ContentDigestMismatch => Self::AdmissionBodyMismatched,
            _ => Self::UnreadableStorage,
        }
    }
}

impl fmt::Display for IntegrityFailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a reopened store's durable state is, judged against what was promised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RecoveryState {
    /// Valid. Content was preserved and no admission names it. The operation
    /// did not become authoritative; the content is reclaimable residue and
    /// proves that nothing historical was recorded.
    UnreachableResidue,
    /// Valid. At least one promised observation is authoritative and every
    /// atomic group is whole. A later optional observation may be absent, which
    /// is truthful porcelain partial completion rather than a transaction to
    /// roll back. A fully recorded promise is the limiting case of the same
    /// state.
    TruthfulPartial,
    /// Invalid. Fail closed.
    IntegrityFailure(IntegrityFailureKind),
}

impl RecoveryState {
    /// Whether this is a state the durability contract permits.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        !matches!(self, Self::IntegrityFailure(_))
    }

    /// Classifies a reopened store against what the interrupted operation had
    /// promised.
    ///
    /// The checks run in order of how much they invalidate: a walk that could
    /// not see a namespace whole first, then the faults it did find, then the
    /// acknowledgements that must have survived, then group atomicity. Only a
    /// store that passes all of them is asked which of the two valid states it
    /// is in.
    ///
    /// Both remaining questions are asked through the ordinary primitives:
    /// acknowledged content is loaded through [`ContentStore::load`], which
    /// verifies it, and acknowledged and promised identities are re-asked
    /// through [`RecordRegistry::lookup`].
    ///
    /// # Errors
    ///
    /// Returns the storage failure that prevented the registry from answering,
    /// because a classification that cannot read the authority has established
    /// nothing.
    pub fn of<P, R>(
        report: &VerificationReport,
        content: &ContentStore<P>,
        registry: &R,
        promised: &Promised,
    ) -> StoreResult<Self>
    where
        P: PhysicalObjectStore + EnumeratesContent,
        R: RecordRegistry,
    {
        classify(report, content, registry, promised)
    }
}

/// The one body of the classification, over erased backends for the same reason
/// the walk is.
fn classify(
    report: &VerificationReport,
    content: &dyn VerifiableStore,
    authority: &dyn VerifiableAuthority,
    promised: &Promised,
) -> StoreResult<RecoveryState> {
    if !report.enumeration_complete() {
        return Ok(RecoveryState::IntegrityFailure(
            IntegrityFailureKind::IncompleteEnumeration,
        ));
    }
    if let Some(finding) = report.findings().first() {
        return Ok(RecoveryState::IntegrityFailure(IntegrityFailureKind::of(
            finding,
        )));
    }

    for digest in &promised.acknowledged_content {
        if content.load(digest).is_err() {
            return Ok(RecoveryState::IntegrityFailure(
                IntegrityFailureKind::AcknowledgedContentLost,
            ));
        }
    }

    for record in &promised.acknowledged_records {
        match authority.admission(record.id())? {
            None => {
                return Ok(RecoveryState::IntegrityFailure(
                    IntegrityFailureKind::AcknowledgedAdmissionLost,
                ));
            }
            Some(found) if found.digest() != record.digest() => {
                return Ok(RecoveryState::IntegrityFailure(
                    IntegrityFailureKind::DivergentAdmission,
                ));
            }
            Some(_) => {}
        }
    }

    let mut authoritative = 0;
    for group in &promised.groups {
        let mut present = 0;
        for id in group {
            if authority.admission(*id)?.is_some() {
                present += 1;
            }
        }
        if present > 0 && present < group.len() {
            return Ok(RecoveryState::IntegrityFailure(
                IntegrityFailureKind::PartiallyVisibleGroup,
            ));
        }
        authoritative += present;
    }

    if authoritative > 0 {
        Ok(RecoveryState::TruthfulPartial)
    } else {
        Ok(RecoveryState::UnreachableResidue)
    }
}

impl fmt::Display for RecoveryState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnreachableResidue => f.write_str("unreachable residue"),
            Self::TruthfulPartial => f.write_str("truthful partial completion"),
            Self::IntegrityFailure(kind) => write!(f, "integrity failure: {kind}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assumed_durable::AssumedDurable;
    use crate::content::Preserved;
    use crate::memory_registry::MemoryRecordRegistry;
    use crate::object_store::{ObjectStat, ObjectStoreCapabilities, PutOutcome};
    use crate::record_registry::RecordTransaction;
    use crate::store_error::assert_kind;
    use giwri_domain::{DigestDomain, RecordKind};
    use std::fs;
    use tempfile::TempDir;

    /// A content store and an authority over it, both in memory, so a test can
    /// arrange exactly the recovered state it wants to classify.
    struct Project {
        content: ContentStore<AssumedDurable<MemoryObjectStore>>,
        registry: MemoryRecordRegistry,
    }

    impl Project {
        fn new() -> Self {
            Self {
                content: ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
                registry: MemoryRecordRegistry::new(),
            }
        }

        fn preserve(&self, bytes: &[u8]) -> Preserved {
            self.content
                .preserve(DigestDomain::FileContent, bytes)
                .expect("preserves a record body")
        }

        fn record(&self, id: RecordId, body: Preserved) {
            let mut transaction = self.registry.begin().expect("opens a transaction");
            transaction.admit(id, body).expect("admits");
            transaction.finalize().expect("finalizes");
        }

        fn verify(&self) -> VerificationReport {
            verify(&self.content, &self.registry)
        }

        fn classify(&self, promised: &Promised) -> RecoveryState {
            RecoveryState::of(&self.verify(), &self.content, &self.registry, promised)
                .expect("the authority answers")
        }

        /// Replaces an installed object's bytes, which no public path can do.
        /// Nothing but a damaged storage stack produces this state, and a
        /// verifier that cannot be shown to catch it has not been tested.
        fn damage(&self, digest: ContentDigest, bytes: &[u8]) {
            let identity = physical_identity(&digest);
            let objects = self.content.physical_objects();
            assert_eq!(objects.remove(&identity), Ok(true), "the object was there");
            objects
                .put_if_absent(&identity, bytes)
                .expect("plants different bytes at the honest identity");
        }

        fn erase(&self, digest: ContentDigest) {
            assert_eq!(
                self.content
                    .physical_objects()
                    .remove(&physical_identity(&digest)),
                Ok(true),
                "the object was there to lose"
            );
        }
    }

    #[test]
    fn a_recorded_history_verifies_and_reports_what_the_walk_covered() {
        let project = Project::new();
        let body = project.preserve(b"a grimoire body");
        let id = RecordId::generate(RecordKind::Grimoire);
        project.record(id, body);

        let report = project.verify();

        assert!(report.is_clean(), "nothing is wrong here: {report}");
        assert!(report.enumeration_complete());
        assert_eq!(report.findings(), &[]);
        assert_eq!(report.admissions_verified(), 1);
        assert_eq!(report.objects_enumerated(), 1);
        assert_eq!(report.residue(), &[]);
        assert_eq!(
            project.classify(&Promised::nothing().attempted(id)),
            RecoveryState::TruthfulPartial
        );
        assert!(
            report
                .to_string()
                .starts_with("1 admissions verified, 1 objects enumerated, 0 unreachable")
        );
        assert!(format!("{report:?}").contains("VerificationReport"));
    }

    #[test]
    fn content_that_no_admission_names_is_valid_unreachable_residue() {
        let project = Project::new();
        let body = project.preserve(b"a body nothing was recorded for");
        let id = RecordId::generate(RecordKind::Grimoire);

        let report = project.verify();

        assert!(report.is_clean(), "residue is valid, not a fault: {report}");
        assert_eq!(report.admissions_verified(), 0);
        assert_eq!(report.objects_enumerated(), 1);
        assert_eq!(
            report.residue(),
            &[physical_identity(&body.digest())],
            "the preserved body is unreferenced"
        );
        assert_eq!(
            project.classify(&Promised::nothing().attempted(id)),
            RecoveryState::UnreachableResidue,
            "Preserve without the Record that would have named it is valid"
        );
    }

    #[test]
    fn an_admission_whose_body_the_store_cannot_provide_fails_closed() {
        let project = Project::new();
        let body = project.preserve(b"a body that will be lost");
        let id = RecordId::generate(RecordKind::Grimoire);
        project.record(id, body);
        project.erase(body.digest());

        let report = project.verify();

        assert!(!report.is_clean());
        assert_eq!(report.admissions_verified(), 0);
        assert_eq!(report.findings().len(), 1);
        assert_eq!(report.findings()[0].kind(), &StoreErrorKind::MissingContent);
        assert_eq!(
            report.findings()[0].location(),
            body.digest().to_string(),
            "the fault names the content identity that could not be provided"
        );
        assert_eq!(
            project.classify(&Promised::nothing().attempted(id)),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::AdmissionBodyMissing),
            "authority whose required content is absent is the invalid state"
        );
    }

    #[test]
    fn an_admission_whose_body_does_not_verify_fails_closed() {
        let project = Project::new();
        let body = project.preserve(b"the honest body");
        let id = RecordId::generate(RecordKind::RitualRevision);
        project.record(id, body);
        project.damage(body.digest(), b"a different body");

        let report = project.verify();

        assert_eq!(report.findings().len(), 1);
        assert_eq!(
            report.findings()[0].kind(),
            &StoreErrorKind::ContentDigestMismatch,
            "the verifier reports the kind an ordinary read reports"
        );
        assert_eq!(
            project.classify(&Promised::nothing().attempted(id)),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::AdmissionBodyMismatched)
        );
    }

    #[test]
    fn the_walk_continues_past_one_fault_and_reports_every_other() {
        let project = Project::new();
        let lost = project.preserve(b"a body that will be lost");
        let damaged = project.preserve(b"a body that will be damaged");
        let sound = project.preserve(b"a body that stays sound");
        for (id, body) in [
            (RecordId::generate(RecordKind::Grimoire), lost),
            (RecordId::generate(RecordKind::RitualRevision), damaged),
            (RecordId::generate(RecordKind::Bloodline), sound),
        ] {
            project.record(id, body);
        }
        project.erase(lost.digest());
        project.damage(damaged.digest(), b"different bytes entirely");

        let report = project.verify();

        assert_eq!(
            report.admissions_verified(),
            1,
            "the sound admission is still verified"
        );
        let kinds: Vec<&StoreErrorKind> = report.findings().iter().map(StoreError::kind).collect();
        assert!(
            kinds.contains(&&StoreErrorKind::MissingContent)
                && kinds.contains(&&StoreErrorKind::ContentDigestMismatch),
            "one fault must not hide the next: {report}"
        );
        assert_eq!(kinds.len(), 2);
    }

    #[test]
    fn a_partially_visible_atomic_group_fails_closed() {
        let project = Project::new();
        let grimoire = RecordId::generate(RecordKind::Grimoire);
        let root = RecordId::generate(RecordKind::RitualRevision);
        project.record(grimoire, project.preserve(b"a grimoire body"));

        let promised = Promised::nothing().atomic_group(&[grimoire, root]);

        assert!(
            project.verify().is_clean(),
            "each object is individually fine"
        );
        assert_eq!(
            project.classify(&promised),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::PartiallyVisibleGroup),
            "an interrupted create must never leave a rootless Grimoire"
        );

        project.record(root, project.preserve(b"a root revision body"));
        assert_eq!(
            project.classify(&promised),
            RecoveryState::TruthfulPartial,
            "the whole group is the other valid outcome"
        );
    }

    #[test]
    fn a_group_none_of_which_is_visible_is_residue_rather_than_a_failure() {
        let project = Project::new();
        project.preserve(b"a grimoire body");
        project.preserve(b"a root revision body");
        let promised = Promised::nothing().atomic_group(&[
            RecordId::generate(RecordKind::Grimoire),
            RecordId::generate(RecordKind::RitualRevision),
        ]);

        assert_eq!(
            project.classify(&promised),
            RecoveryState::UnreachableResidue,
            "neither admission is authoritative, and both bodies are reclaimable"
        );
        assert_eq!(project.verify().residue().len(), 2);
    }

    #[test]
    fn an_acknowledged_value_that_no_longer_verifies_fails_closed() {
        let project = Project::new();
        let body = project.preserve(b"an acknowledged value");
        let promised = Promised::nothing().acknowledged_content(body.digest());

        assert_eq!(
            project.classify(&promised),
            RecoveryState::UnreachableResidue,
            "an acknowledged value that is still there is not a fault"
        );

        project.damage(body.digest(), b"something else entirely");
        assert_eq!(
            project.classify(&promised),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::AcknowledgedContentLost),
            "successful Preserve is durable; a value that stopped verifying breaks that"
        );
    }

    #[test]
    fn an_acknowledged_admission_that_disappeared_fails_closed() {
        let project = Project::new();
        let body = project.preserve(b"an acknowledged record body");
        let id = RecordId::generate(RecordKind::Grimoire);
        let acknowledged = RegisteredRecord::new(id, body.digest());

        assert_eq!(
            project.classify(&Promised::nothing().acknowledged_record(acknowledged)),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::AcknowledgedAdmissionLost),
            "successful finalization is durable; a lost admission breaks that"
        );

        project.record(id, body);
        assert_eq!(
            project.classify(&Promised::nothing().acknowledged_record(acknowledged)),
            RecoveryState::UnreachableResidue,
            "an acknowledged admission that survived is not a fault"
        );
    }

    #[test]
    fn an_acknowledged_identity_naming_a_different_body_fails_closed() {
        let project = Project::new();
        let recorded = project.preserve(b"the body that was recorded");
        let other = project.preserve(b"a body that was never recorded here");
        let id = RecordId::generate(RecordKind::RitualRevision);
        project.record(id, recorded);

        assert_eq!(
            project.classify(
                &Promised::nothing().acknowledged_record(RegisteredRecord::new(id, other.digest()))
            ),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::DivergentAdmission),
            "one identity admitted to two different bodies is never resolved by choosing"
        );
    }

    #[test]
    fn a_truthful_partial_leaves_the_earlier_observation_authoritative() {
        let project = Project::new();
        let revision = RecordId::generate(RecordKind::RitualRevision);
        let advance = RecordId::generate(RecordKind::BloodlineAdvance);
        project.record(revision, project.preserve(b"a revision body"));

        assert_eq!(
            project.classify(&Promised::nothing().attempted(revision).attempted(advance)),
            RecoveryState::TruthfulPartial,
            "a RitualRevision with no BloodlineAdvance is a valid recovered state"
        );
    }

    #[test]
    fn an_enumeration_that_could_not_complete_is_itself_a_failure() {
        let root = TempDir::new().expect("a temporary directory");
        let content = ContentStore::new(
            LocalObjectStore::create(root.path()).expect("creates the object layout"),
        );
        let registry = MemoryRecordRegistry::new();
        let body = content
            .preserve(DigestDomain::FileContent, b"a preserved body")
            .expect("preserves");
        assert!(
            verify(&content, &registry).is_clean(),
            "the layout is sound before it is damaged"
        );

        let shard = root
            .path()
            .join(".giwri/store/objects")
            .join(physical_identity(&body.digest()).as_str())
            .parent()
            .expect("the object has a containing shard")
            .to_path_buf();
        fs::write(shard.join("trailing "), b"a name no identity can hold")
            .expect("writes an entry the layout does not define");

        let report = verify(&content, &registry);

        assert!(!report.is_clean());
        assert!(!report.enumeration_complete());
        assert_eq!(report.objects_enumerated(), 0);
        assert_eq!(report.residue(), &[]);
        assert_eq!(
            report.findings()[0].kind(),
            &StoreErrorKind::UnexpectedStoreEntry("trailing ".to_owned())
        );
        assert!(report.to_string().contains("the content namespace"));
        assert_eq!(
            RecoveryState::of(&report, &content, &registry, &Promised::nothing())
                .expect("classification still answers"),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::IncompleteEnumeration),
            "a walk that did not see the namespace whole claims nothing about it"
        );
    }

    #[test]
    fn an_authority_that_cannot_be_enumerated_stops_the_walk_too() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = RefusingRegistry;
        content
            .preserve(DigestDomain::FileContent, b"a preserved body")
            .expect("preserves, so the content namespace is not empty");

        let report = verify(&content, &registry);

        assert!(!report.enumeration_complete());
        assert_eq!(report.admissions_verified(), 0);
        assert_eq!(
            report.residue(),
            &[],
            "a store whose authority could not be read has nothing to call unreferenced"
        );
        assert_kind(
            &report.findings()[0],
            &StoreErrorKind::UnreadableRecordRegistry(String::new()),
        );
        assert!(report.to_string().contains("the authority namespace"));
        assert_eq!(
            RecoveryState::of(&report, &content, &registry, &Promised::nothing())
                .expect("classification answers from the report alone"),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::IncompleteEnumeration)
        );
    }

    #[test]
    fn storage_that_cannot_answer_leaves_the_recovered_state_unknown() {
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"a body the store refuses");
        let content = ContentStore::new(RefusingObjects(physical_identity(&digest)));
        let registry = MemoryRecordRegistry::new();
        let body = Preserved::forged_for(digest);
        let id = RecordId::generate(RecordKind::Grimoire);
        let mut transaction = registry.begin().expect("opens a transaction");
        transaction.admit(id, body).expect("admits");
        transaction.finalize().expect("finalizes");

        let report = verify(&content, &registry);

        assert_kind(
            &report.findings()[0],
            &StoreErrorKind::UnreadableObjectStore(String::new()),
        );
        assert_eq!(
            RecoveryState::of(&report, &content, &registry, &Promised::nothing())
                .expect("classification answers from the report alone"),
            RecoveryState::IntegrityFailure(IntegrityFailureKind::UnreadableStorage),
            "a store that cannot answer has not established a valid state"
        );
    }

    #[test]
    fn a_registry_that_cannot_answer_during_classification_reaches_the_caller() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let sound = verify(&content, &MemoryRecordRegistry::new());
        assert!(sound.is_clean(), "the report itself is clean");

        let refused = RecoveryState::of(
            &sound,
            &content,
            &RefusingRegistry,
            &Promised::nothing().attempted(RecordId::generate(RecordKind::Grimoire)),
        )
        .expect_err("a classification that cannot read the authority establishes nothing");
        assert_kind(
            &refused,
            &StoreErrorKind::UnreadableRecordRegistry(String::new()),
        );

        let acknowledged = RecoveryState::of(
            &sound,
            &content,
            &RefusingRegistry,
            &Promised::nothing().acknowledged_record(RegisteredRecord::new(
                RecordId::generate(RecordKind::Grimoire),
                ContentDigest::compute(DigestDomain::FileContent, b"a body"),
            )),
        )
        .expect_err("the acknowledgement check propagates it too");
        assert_kind(
            &acknowledged,
            &StoreErrorKind::UnreadableRecordRegistry(String::new()),
        );
    }

    #[test]
    fn every_recovered_state_and_failure_renders_and_says_whether_it_is_valid() {
        assert!(RecoveryState::UnreachableResidue.is_valid());
        assert!(RecoveryState::TruthfulPartial.is_valid());
        assert_eq!(
            RecoveryState::UnreachableResidue.to_string(),
            "unreachable residue"
        );
        assert_eq!(
            RecoveryState::TruthfulPartial.to_string(),
            "truthful partial completion"
        );

        let expected = [
            "admission_body_missing",
            "admission_body_mismatched",
            "partially_visible_group",
            "acknowledged_content_lost",
            "acknowledged_admission_lost",
            "divergent_admission",
            "incomplete_enumeration",
            "unreadable_storage",
        ];
        assert_eq!(expected.len(), IntegrityFailureKind::ALL.len());
        let mut names = BTreeSet::new();
        for (index, name) in expected.into_iter().enumerate() {
            let kind = IntegrityFailureKind::ALL[index];
            assert_eq!(kind.as_str(), name);
            assert_eq!(kind.to_string(), name);
            assert!(!RecoveryState::IntegrityFailure(kind).is_valid());
            assert_eq!(
                RecoveryState::IntegrityFailure(kind).to_string(),
                format!("integrity failure: {name}")
            );
            names.insert(name);
        }
        assert_eq!(names.len(), IntegrityFailureKind::ALL.len());
        assert!(
            format!("{:?}", IntegrityFailureKind::DivergentAdmission)
                .contains("DivergentAdmission")
        );
    }

    #[test]
    fn a_promise_carries_exactly_what_it_was_told() {
        let id = RecordId::generate(RecordKind::Grimoire);
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"a body");
        let promised = Promised::nothing()
            .attempted(id)
            .acknowledged_content(digest)
            .acknowledged_record(RegisteredRecord::new(id, digest));

        assert_eq!(promised.groups, vec![vec![id]]);
        assert_eq!(promised.acknowledged_content, vec![digest]);
        assert_eq!(
            promised.acknowledged_records,
            vec![RegisteredRecord::new(id, digest)]
        );
        assert_eq!(Promised::nothing(), Promised::default());
        assert_ne!(promised, Promised::nothing());
        assert_eq!(promised.clone(), promised);
        assert!(format!("{promised:?}").contains("Promised"));
    }

    #[test]
    fn the_landed_adapters_both_answer_the_enumeration_the_walk_needs() {
        let memory = MemoryObjectStore::new();
        let root = TempDir::new().expect("a temporary directory");
        let local = LocalObjectStore::create(root.path()).expect("creates the object layout");
        let identity = physical_identity(&ContentDigest::compute(
            DigestDomain::FileContent,
            b"an enumerated value",
        ));
        memory
            .put_if_absent(&identity, b"an enumerated value")
            .expect("stores");
        local
            .put_if_absent(&identity, b"an enumerated value")
            .expect("stores");

        assert_eq!(
            EnumeratesContent::stored_identities(&memory),
            Ok(vec![identity.clone()])
        );
        assert_eq!(
            EnumeratesContent::stored_identities(&local),
            Ok(vec![identity])
        );
    }

    #[test]
    fn the_refusing_adapters_answer_every_operation_the_way_they_claim() {
        let identity = physical_identity(&ContentDigest::compute(
            DigestDomain::FileContent,
            b"a value nothing will serve",
        ));

        let objects = RefusingObjects(identity.clone());
        assert_eq!(
            objects.put_if_absent(&identity, b"anything"),
            Ok(PutOutcome::Stored)
        );
        assert_eq!(objects.contains(&identity), Ok(true));
        assert_eq!(objects.stat(&identity), Ok(None));
        assert_eq!(objects.remove(&identity), Ok(false));
        assert_eq!(
            objects.capabilities(),
            ObjectStoreCapabilities::none(),
            "an adapter that will not serve what it holds promises nothing"
        );
        assert_eq!(
            EnumeratesContent::stored_identities(&objects),
            Ok(vec![identity])
        );

        assert_kind(
            &RefusingRegistry
                .begin()
                .expect_err("a registry that refuses everything opens no transaction"),
            &StoreErrorKind::UnwritableRecordRegistry(String::new()),
        );
        assert_eq!(
            RefusingRegistry.capabilities(),
            crate::record_registry::RegistryCapabilities::none()
        );
    }

    /// A registry that refuses to answer, so the verifier's own propagation is
    /// exercised rather than inferred.
    struct RefusingRegistry;

    impl RecordRegistry for RefusingRegistry {
        type Transaction<'registry> = crate::memory_registry::MemoryTransaction<'registry>;

        fn lookup(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>> {
            Err(StoreError::new(
                id.to_string(),
                StoreErrorKind::UnreadableRecordRegistry("refused".to_owned()),
            ))
        }

        fn enumerate(
            &self,
            _kind: Option<giwri_domain::RecordKind>,
        ) -> StoreResult<Vec<RegisteredRecord>> {
            Err(StoreError::new(
                "registry",
                StoreErrorKind::UnreadableRecordRegistry("refused".to_owned()),
            ))
        }

        fn begin(&self) -> StoreResult<Self::Transaction<'_>> {
            Err(StoreError::new(
                "registry",
                StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
            ))
        }

        fn capabilities(&self) -> crate::record_registry::RegistryCapabilities {
            crate::record_registry::RegistryCapabilities::none()
        }
    }

    /// An object adapter that enumerates one identity and then refuses to serve
    /// it, which is the shape of a storage stack that has stopped answering.
    struct RefusingObjects(StorageObjectId);

    impl PhysicalObjectStore for RefusingObjects {
        fn put_if_absent(&self, _id: &StorageObjectId, _bytes: &[u8]) -> StoreResult<PutOutcome> {
            Ok(PutOutcome::Stored)
        }

        fn get(&self, id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>> {
            Err(StoreError::new(
                id.as_str(),
                StoreErrorKind::UnreadableObjectStore("refused".to_owned()),
            ))
        }

        fn contains(&self, _id: &StorageObjectId) -> StoreResult<bool> {
            Ok(true)
        }

        fn stat(&self, _id: &StorageObjectId) -> StoreResult<Option<ObjectStat>> {
            Ok(None)
        }

        fn remove(&self, _id: &StorageObjectId) -> StoreResult<bool> {
            Ok(false)
        }

        fn capabilities(&self) -> ObjectStoreCapabilities {
            ObjectStoreCapabilities::none()
        }
    }

    impl EnumeratesContent for RefusingObjects {
        fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>> {
            Ok(vec![self.0.clone()])
        }
    }
}
