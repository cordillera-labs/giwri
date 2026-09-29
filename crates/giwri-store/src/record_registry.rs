//! Transactional authoritative admission: which content has historical standing.
//!
//! > **Preserve makes immutable content durable. Record establishes
//! > authoritative historical standing for it.**
//!
//! The [`ContentStore`](crate::ContentStore) below this layer knows bytes and
//! the identities that name them. It does not know which of those values are
//! authoritative facts, and it must not: the CAS may legitimately hold objects
//! that no historical observation ever named. The registry is the layer that
//! decides, and its irreducible durable responsibility is one association:
//!
//! ```text
//! RecordId -> ContentDigest<canonical-record-body>
//! ```
//!
//! Two identities, nothing else. The registry is not a second home for record
//! bytes; a backend that happens to store blobs conveniently is not a reason to
//! keep a second copy of anything. What the registry adds to the CAS is
//! authority and transactional visibility.
//!
//! Three rules give this module its shape:
//!
//! - **Preserve before Record is structural.** [`RecordTransaction::admit`]
//!   accepts a [`Preserved`] token, not a bare digest. A caller physically
//!   cannot admit a record body it has not durably preserved, because the only
//!   way to obtain the token is a Preserve that crossed its durability barrier.
//!   A durable adapter additionally re-checks presence before it finalizes,
//!   because a token is evidence about the past and finalization is a promise
//!   about the future.
//! - **Identity converges, never overwrites.** Admitting the same [`RecordId`]
//!   to the same digest again is ordinary decentralized convergence and
//!   succeeds. Admitting it to a different digest is an integrity failure and
//!   changes nothing. Divergent history is preserved as a rejection, not
//!   collapsed by a last-writer-wins rule.
//! - **The backend is invisible.** Nothing in this module names a database, a
//!   table, a journal, a pragma, or a rename. Adapters translate their own
//!   failures into the crate's located rejections at their own boundary, so a
//!   caller sees one integrity taxonomy whichever adapter answered.
//!
//! Secondary structures — kind-scoped discovery, correspondence lookups,
//! whatever a backend finds efficient — are rebuildable indexes over the
//! admitted associations. They are never canonical identity, and an adapter that
//! lost one has lost an optimisation rather than a historical fact.

use crate::content::Preserved;
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, DigestDomain, RecordId, RecordKind};
use std::fmt;

/// One authoritative admission: a durable record identity and the canonical
/// immutable body it names.
///
/// The identity answers *which historical fact is this*; the digest answers
/// *which immutable bytes encode it*. Two independently created observations
/// stay distinct even when their bodies are byte-identical, which is why the
/// pair is carried rather than either half alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegisteredRecord {
    id: RecordId,
    digest: ContentDigest,
}

impl RegisteredRecord {
    /// The admission associating `id` with the record body `digest` names.
    #[must_use]
    pub const fn new(id: RecordId, digest: ContentDigest) -> Self {
        Self { id, digest }
    }

    /// The durable identity of the historical fact.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The record family this observation belongs to.
    #[must_use]
    pub const fn kind(&self) -> RecordKind {
        self.id.kind()
    }

    /// The content identity of the canonical record body.
    #[must_use]
    pub const fn digest(&self) -> ContentDigest {
        self.digest
    }

    /// The canonical rendering of the record identity, which is also the order
    /// enumeration reports admissions in.
    #[must_use]
    pub fn key(&self) -> String {
        self.id.to_string()
    }
}

impl fmt::Display for RegisteredRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} -> {}", self.id, self.digest)
    }
}

/// Decides what an identity that is already spoken for means: convergence when
/// it names the same record body, and an integrity failure otherwise.
///
/// This is the one place the identity law is decided for every adapter — the
/// second rule of this module, "identity converges, never overwrites", as
/// code. An adapter calls it wherever it looks an admission up against what it
/// already holds (the staged group, the visible admissions, and the
/// authoritative re-check inside the transaction that would finalize), so the
/// answer cannot differ between those checks or between backends.
pub(crate) fn converges(
    existing: Option<&RegisteredRecord>,
    admitted: &RegisteredRecord,
) -> StoreResult<()> {
    match existing {
        Some(existing) if existing.digest() != admitted.digest() => Err(StoreError::new(
            admitted.key(),
            StoreErrorKind::RecordIdentityConflict,
        )),
        Some(_) | None => Ok(()),
    }
}

/// Proof that one transaction's admissions became durable and atomically
/// visible.
///
/// Like [`Preserved`], this cannot be built outside the crate: the only way to
/// hold one is a [`RecordTransaction::finalize`] that returned. A caller that
/// has one may rely on every admission it names surviving recovery, which is
/// what makes it worth carrying rather than discarding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finalized {
    admitted: Vec<RegisteredRecord>,
}

impl Finalized {
    /// The admissions this transaction made durable, in record-identity order.
    pub(crate) fn of(admitted: Vec<RegisteredRecord>) -> Self {
        Self { admitted }
    }

    /// The admissions this transaction made durable, in record-identity order.
    #[must_use]
    pub fn admitted(&self) -> &[RegisteredRecord] {
        &self.admitted
    }

    /// How many admissions became authoritative together.
    #[must_use]
    pub fn len(&self) -> usize {
        self.admitted.len()
    }

    /// Whether the transaction finalized without admitting anything.
    ///
    /// An empty transaction is valid and is not an error: a caller that decided
    /// there was nothing to record has recorded nothing, atomically.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.admitted.is_empty()
    }
}

impl fmt::Display for Finalized {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, record) in self.admitted.iter().enumerate() {
            if index > 0 {
                f.write_str("; ")?;
            }
            write!(f, "{record}")?;
        }
        if self.admitted.is_empty() {
            f.write_str("nothing admitted")?;
        }
        Ok(())
    }
}

/// One property a record-registry adapter may claim.
///
/// These are the executable form of the registry-role guarantees the storage
/// semantics require an adapter to be validated against. They are the registry's
/// own list rather than the physical object store's: streaming and object-size
/// limits mean nothing to a store of two short identities, and atomic group
/// admission means everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegistryProperty {
    /// Re-admitting one identity to the same record body converges instead of
    /// failing.
    IdempotentAdmission,
    /// Admitting one identity to a different record body is refused, and
    /// changes nothing.
    IdentityConflictRejected,
    /// Every admission of one transaction becomes visible together or not at
    /// all.
    AtomicGroup,
    /// A finalized transaction survives the registry that finalized it.
    DurableAfterFinalization,
    /// Abandoning a transaction without finalizing it leaves nothing behind.
    AbandonedTransactionIsInvisible,
    /// A finalized admission is visible to the next lookup.
    ReadAfterFinalization,
    /// Admissions can be discovered scoped to one record family.
    KindScopedEnumeration,
    /// No transaction finalizes referencing a record body whose Preserve has
    /// not completed.
    PreserveBeforeRecord,
    /// Whatever secondary structures the adapter maintains can be regenerated
    /// from the admitted associations, and are never canonical identity.
    RebuildableIndexes,
    /// Independent transactions may run without corrupting each other.
    ConcurrentTransactionSafe,
}

impl RegistryProperty {
    /// Every property an adapter may claim.
    pub const ALL: [Self; 10] = [
        Self::IdempotentAdmission,
        Self::IdentityConflictRejected,
        Self::AtomicGroup,
        Self::DurableAfterFinalization,
        Self::AbandonedTransactionIsInvisible,
        Self::ReadAfterFinalization,
        Self::KindScopedEnumeration,
        Self::PreserveBeforeRecord,
        Self::RebuildableIndexes,
        Self::ConcurrentTransactionSafe,
    ];

    /// The stable machine name of this property.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IdempotentAdmission => "idempotent_admission",
            Self::IdentityConflictRejected => "identity_conflict_rejected",
            Self::AtomicGroup => "atomic_group",
            Self::DurableAfterFinalization => "durable_after_finalization",
            Self::AbandonedTransactionIsInvisible => "abandoned_transaction_is_invisible",
            Self::ReadAfterFinalization => "read_after_finalization",
            Self::KindScopedEnumeration => "kind_scoped_enumeration",
            Self::PreserveBeforeRecord => "preserve_before_record",
            Self::RebuildableIndexes => "rebuildable_indexes",
            Self::ConcurrentTransactionSafe => "concurrent_transaction_safe",
        }
    }

    const fn bit(self) -> u16 {
        1 << (self as u16)
    }
}

impl fmt::Display for RegistryProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What one record-registry adapter promises.
///
/// Capabilities are a claim the adapter makes about itself, which the shared
/// conformance suite then holds it to. Claiming a property and failing its case
/// is a hard failure; declining to claim one is an honest answer that shows in
/// the report as a named skip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistryCapabilities {
    claimed: u16,
    max_group_admissions: Option<u64>,
}

impl RegistryCapabilities {
    /// An adapter that claims nothing.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            claimed: 0,
            max_group_admissions: None,
        }
    }

    /// An adapter that claims exactly `properties`.
    #[must_use]
    pub const fn claiming(properties: &[RegistryProperty]) -> Self {
        let mut claimed = 0;
        let mut index = 0;
        while index < properties.len() {
            claimed |= properties[index].bit();
            index += 1;
        }
        Self {
            claimed,
            max_group_admissions: None,
        }
    }

    /// The same claim, with a practical largest atomic group declared.
    #[must_use]
    pub const fn within(self, max_group_admissions: u64) -> Self {
        Self {
            max_group_admissions: Some(max_group_admissions),
            ..self
        }
    }

    /// Whether this adapter claims `property`.
    #[must_use]
    pub const fn claims(self, property: RegistryProperty) -> bool {
        self.claimed & property.bit() != 0
    }

    /// The largest atomic group this adapter is prepared to admit, where it
    /// declares one. `None` means the adapter declares no practical limit.
    #[must_use]
    pub const fn max_group_admissions(self) -> Option<u64> {
        self.max_group_admissions
    }
}

impl fmt::Display for RegistryCapabilities {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for property in RegistryProperty::ALL {
            if self.claims(property) {
                if !first {
                    f.write_str(", ")?;
                }
                f.write_str(property.as_str())?;
                first = false;
            }
        }
        if first {
            f.write_str("nothing claimed")?;
        }
        match self.max_group_admissions {
            Some(limit) => write!(f, "; at most {limit} admissions per group"),
            None => Ok(()),
        }
    }
}

/// The preserved content a registry may consult, and that a caller preserves
/// record bodies through.
///
/// This is the object-safe view of the logical CAS. A durable adapter holds one
/// so it can re-check, before it finalizes, that every body it is about to make
/// authoritative is really there — the defensive half of *Preserve before
/// Record*, beneath the structural half that [`Preserved`] enforces. Carrying it
/// as a trait rather than a concrete store keeps the registry free of a physical
/// adapter's type, which is the whole point of the seam.
pub trait PreservedContent: Send + Sync {
    /// Preserves a canonical record body of `domain`, returning only once it is
    /// durable.
    ///
    /// The registry itself is content-opaque and never chooses a domain; the
    /// caller that constructed the body decides what kind of value it is.
    ///
    /// # Errors
    ///
    /// Returns whatever storage failure prevented the value from becoming
    /// durable.
    fn preserve_body(&self, domain: DigestDomain, bytes: &[u8]) -> StoreResult<Preserved>;

    /// Whether a body is stored under `digest`.
    ///
    /// Presence is not authority. This answers only the question the ordering
    /// law asks: could the CAS provide this body if a recovered registry claimed
    /// it as authoritative?
    ///
    /// # Errors
    ///
    /// Returns the underlying storage failure when the content store cannot
    /// answer.
    fn holds_body(&self, digest: &ContentDigest) -> StoreResult<bool>;
}

/// The authoritative admission layer over one backend.
///
/// Implementations must never make backend mechanism visible to the layers
/// above: identities in, admissions out, and nothing about how or where. The
/// contract imposes no store-wide lock of its own — a backend may serialize its
/// own writers, but that is a property of the adapter to declare, never a
/// requirement the domain inherits.
pub trait RecordRegistry {
    /// The transaction type this registry hands out.
    ///
    /// It borrows the registry for as long as it lives, which is what makes
    /// abandonment structural: a transaction cannot outlive the registry it
    /// would have admitted into.
    type Transaction<'registry>: RecordTransaction + 'registry
    where
        Self: 'registry;

    /// The admission `id` names, or `None` when this identity has none.
    ///
    /// An identity with no admission is absent, not an error: the CAS may hold
    /// its body as unreachable residue, and residue proves nothing was
    /// recorded.
    ///
    /// # Errors
    ///
    /// Returns the underlying storage failure when the backend cannot answer.
    fn lookup(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>>;

    /// A complete point-in-time view of every admission, or every admission of
    /// one record family, in record-identity order.
    ///
    /// The returned vector represents the admitted records at one point
    /// during this call: it includes every admission recorded at that point,
    /// excludes transactions not yet finalized, and does not change when later
    /// admissions are finalized. `None` selects all record families; `Some`
    /// selects that family's admissions from the same kind of complete
    /// snapshot. This is the view migration, verification, and index rebuilding
    /// need. Completeness is the invariant: an adapter that cannot yield every
    /// admission in its snapshot must fail rather than report a history it
    /// never saw.
    ///
    /// # Errors
    ///
    /// Returns the underlying storage failure when the backend cannot complete
    /// the enumeration.
    fn enumerate(&self, kind: Option<RecordKind>) -> StoreResult<Vec<RegisteredRecord>>;

    /// Opens a transaction in which related admissions become authoritative
    /// together.
    ///
    /// # Errors
    ///
    /// Returns the underlying storage failure when the backend cannot open a
    /// transaction, or a durability interruption when an observer stopped the
    /// operation at the opening boundary.
    fn begin(&self) -> StoreResult<Self::Transaction<'_>>;

    /// What this adapter promises.
    fn capabilities(&self) -> RegistryCapabilities;
}

/// One group of admissions that become authoritative together, or not at all.
///
/// Dropping a transaction without finalizing it abandons it. That is the
/// ordinary way to give up: nothing becomes visible, no partial state survives,
/// and no cleanup call has to be remembered.
pub trait RecordTransaction {
    /// Adds `id -> body` to this transaction.
    ///
    /// The body arrives as [`Preserved`], so an identity can only ever be
    /// associated with content whose Preserve completed durably.
    ///
    /// Re-admitting an identity already associated with the same digest — in
    /// this transaction or in already-authoritative history — converges and
    /// changes nothing. Associating it with a different digest is an integrity
    /// failure. An adapter reports a conflict at the earliest point it can see
    /// one and re-checks authoritatively before finalizing, so a conflict that
    /// only became visible later still stops the transaction.
    ///
    /// # Errors
    ///
    /// Returns [`crate::StoreErrorKind::RecordIdentityConflict`] when `id` is
    /// already associated with a different record body, a durability
    /// interruption when an observer stopped the operation, or the underlying
    /// storage failure when the backend cannot answer.
    fn admit(&mut self, id: RecordId, body: Preserved) -> StoreResult<()>;

    /// Makes every admission of this transaction durable and atomically
    /// visible.
    ///
    /// Returns only after the backend's finalization barrier completed. After
    /// it returns, recovery exposes every admission this transaction made —
    /// never a subset.
    ///
    /// # Errors
    ///
    /// Returns [`crate::StoreErrorKind::RecordIdentityConflict`] when an
    /// admission conflicts with authoritative history,
    /// [`crate::StoreErrorKind::UnpreservedRecordBody`] when a record body's
    /// Preserve did not complete, a durability interruption when an observer
    /// stopped the operation at a named boundary, or the underlying storage
    /// failure when the backend could not finalize.
    fn finalize(self) -> StoreResult<Finalized>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::DigestDomain;

    fn digest(bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, bytes)
    }

    #[test]
    fn an_admission_carries_the_identity_and_the_bytes_that_encode_it() {
        let id = RecordId::generate(RecordKind::Grimoire);
        let body = digest(b"a canonical record body");
        let record = RegisteredRecord::new(id, body);

        assert_eq!(record.id(), id);
        assert_eq!(record.kind(), RecordKind::Grimoire);
        assert_eq!(record.digest(), body);
        assert_eq!(record.key(), id.to_string());
        assert_eq!(record.to_string(), format!("{id} -> {body}"));
        assert_eq!(record, RegisteredRecord::new(id, body));
        assert!(format!("{record:?}").contains("RegisteredRecord"));
    }

    #[test]
    fn identical_bodies_never_merge_two_independently_created_observations() {
        let body = digest(b"byte-identical bodies");
        let first = RegisteredRecord::new(RecordId::generate(RecordKind::RitualRevision), body);
        let second = RegisteredRecord::new(RecordId::generate(RecordKind::RitualRevision), body);

        assert_eq!(first.digest(), second.digest());
        assert_ne!(
            first, second,
            "content equality is correspondence, never historical identity"
        );
    }

    #[test]
    fn a_finalization_names_everything_it_made_authoritative() {
        let grimoire = RegisteredRecord::new(
            RecordId::generate(RecordKind::Grimoire),
            digest(b"grimoire"),
        );
        let revision = RegisteredRecord::new(
            RecordId::generate(RecordKind::RitualRevision),
            digest(b"revision"),
        );
        let finalized = Finalized::of(vec![grimoire, revision]);

        assert_eq!(finalized.len(), 2);
        assert!(!finalized.is_empty());
        assert_eq!(finalized.admitted(), &[grimoire, revision]);
        assert_eq!(
            finalized.to_string(),
            format!("{grimoire}; {revision}"),
            "a finalization renders every admission it carries"
        );
        assert!(format!("{finalized:?}").contains("Finalized"));

        let nothing = Finalized::of(Vec::new());
        assert!(nothing.is_empty());
        assert_eq!(nothing.len(), 0);
        assert_eq!(nothing.to_string(), "nothing admitted");
        assert_ne!(nothing, finalized);
    }

    #[test]
    fn every_registry_property_has_a_stable_name_and_its_own_bit() {
        let expected = [
            (
                RegistryProperty::IdempotentAdmission,
                "idempotent_admission",
            ),
            (
                RegistryProperty::IdentityConflictRejected,
                "identity_conflict_rejected",
            ),
            (RegistryProperty::AtomicGroup, "atomic_group"),
            (
                RegistryProperty::DurableAfterFinalization,
                "durable_after_finalization",
            ),
            (
                RegistryProperty::AbandonedTransactionIsInvisible,
                "abandoned_transaction_is_invisible",
            ),
            (
                RegistryProperty::ReadAfterFinalization,
                "read_after_finalization",
            ),
            (
                RegistryProperty::KindScopedEnumeration,
                "kind_scoped_enumeration",
            ),
            (
                RegistryProperty::PreserveBeforeRecord,
                "preserve_before_record",
            ),
            (RegistryProperty::RebuildableIndexes, "rebuildable_indexes"),
            (
                RegistryProperty::ConcurrentTransactionSafe,
                "concurrent_transaction_safe",
            ),
        ];

        assert_eq!(expected.len(), RegistryProperty::ALL.len());
        let mut bits = Vec::new();
        for (index, (property, name)) in expected.into_iter().enumerate() {
            assert_eq!(RegistryProperty::ALL[index], property);
            assert_eq!(property.as_str(), name);
            assert_eq!(property.to_string(), name);
            bits.push(property.bit());
        }
        bits.sort_unstable();
        bits.dedup();
        assert_eq!(
            bits.len(),
            RegistryProperty::ALL.len(),
            "no two properties may share a bit"
        );
    }

    #[test]
    fn a_claim_answers_for_every_property_it_did_and_did_not_make() {
        let claimed = RegistryCapabilities::claiming(&[
            RegistryProperty::AtomicGroup,
            RegistryProperty::IdempotentAdmission,
        ]);

        for property in RegistryProperty::ALL {
            let expected = matches!(
                property,
                RegistryProperty::AtomicGroup | RegistryProperty::IdempotentAdmission
            );
            assert_eq!(claimed.claims(property), expected, "for {property}");
        }

        assert_eq!(claimed.max_group_admissions(), None);
        assert_eq!(claimed.within(64).max_group_admissions(), Some(64));
        assert_eq!(
            claimed.to_string(),
            "idempotent_admission, atomic_group",
            "properties render in declaration order"
        );
        assert_eq!(
            claimed.within(64).to_string(),
            "idempotent_admission, atomic_group; at most 64 admissions per group"
        );
    }

    #[test]
    fn an_adapter_that_claims_nothing_says_so() {
        let nothing = RegistryCapabilities::none();

        for property in RegistryProperty::ALL {
            assert!(!nothing.claims(property), "for {property}");
        }
        assert_eq!(nothing, RegistryCapabilities::claiming(&[]));
        assert_eq!(nothing.to_string(), "nothing claimed");
        assert_eq!(
            nothing.within(1).to_string(),
            "nothing claimed; at most 1 admissions per group"
        );
        assert!(format!("{nothing:?}").contains("RegistryCapabilities"));
    }
}
