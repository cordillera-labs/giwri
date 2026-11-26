//! Exhaustive local CAS inventory, typed reachability, and explicit removal.

#[path = "record_references.rs"]
mod record_references;

use self::record_references::decode_record_references;
use crate::EffectiveConfigurationSnapshot;
use giwri_domain::{ContentDigest, DigestDomain, RecordId, RecordKind, StorageObjectId};
use giwri_store::{
    ContentDescriptor, ContentIndex, ContentStore, LocalObjectStore, PhysicalObjectStore,
    RecordRegistry, StoreError, digest_from_physical_identity, physical_identity,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::error::Error;
use std::fmt;

/// One valid, locally stored object that no admitted history record reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalCasReclamationCandidate {
    digest: ContentDigest,
    payload_bytes: u64,
}

impl LocalCasReclamationCandidate {
    pub(super) const fn new(digest: ContentDigest, payload_bytes: u64) -> Self {
        Self {
            digest,
            payload_bytes,
        }
    }

    /// The content identity of the candidate.
    #[must_use]
    pub const fn digest(&self) -> ContentDigest {
        self.digest
    }

    /// The stored payload length, not an estimate of filesystem allocation.
    #[must_use]
    pub const fn payload_bytes(&self) -> u64 {
        self.payload_bytes
    }
}

/// A complete read-only result over the local CAS inventory and record snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCasReclamationPlan {
    record_count: usize,
    object_count: usize,
    reachable_count: usize,
    candidates: Vec<LocalCasReclamationCandidate>,
    candidate_payload_bytes: u64,
}

impl LocalCasReclamationPlan {
    /// Number of admitted records included as reachability roots.
    #[must_use]
    pub const fn record_count(&self) -> usize {
        self.record_count
    }

    /// Number of physical objects completely enumerated and verified.
    #[must_use]
    pub const fn object_count(&self) -> usize {
        self.object_count
    }

    /// Number of locally stored objects reached from registered history.
    #[must_use]
    pub const fn reachable_count(&self) -> usize {
        self.reachable_count
    }

    /// Every valid unreachable object, in stable physical-identity order.
    #[must_use]
    pub fn candidates(&self) -> &[LocalCasReclamationCandidate] {
        &self.candidates
    }

    /// Sum of candidate payload lengths; not filesystem allocation.
    #[must_use]
    pub const fn candidate_payload_bytes(&self) -> u64 {
        self.candidate_payload_bytes
    }
}

/// Successful result of a local CAS apply operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalCasReclamationReport {
    record_count: usize,
    object_count: usize,
    removed_count: usize,
    removed_payload_bytes: u64,
}

impl LocalCasReclamationReport {
    /// Number of admitted records included as reachability roots.
    #[must_use]
    pub const fn record_count(self) -> usize {
        self.record_count
    }

    /// Number of physical objects completely enumerated and verified.
    #[must_use]
    pub const fn object_count(self) -> usize {
        self.object_count
    }

    /// Number of CAS objects removed.
    #[must_use]
    pub const fn removed_count(self) -> usize {
        self.removed_count
    }

    /// Sum of removed object payload lengths; not filesystem blocks freed.
    #[must_use]
    pub const fn removed_payload_bytes(self) -> u64 {
        self.removed_payload_bytes
    }
}

/// Refusal during an exhaustive local CAS plan or apply.
#[derive(Debug)]
pub enum LocalCasReclamationError {
    /// The underlying store or registry could not provide a complete answer.
    Storage(StoreError),
    /// A body decoder rejected an admitted record.
    MalformedRecordBody { kind: RecordKind, detail: String },
    /// A reachable effective configuration could not be decoded to follow
    /// its typed invocation-value references.
    MalformedEffectiveConfiguration(String),
    /// The registry associates one identity with bytes that name another.
    BodyIdentityMismatch { admission: RecordId, body: RecordId },
    /// The registered body uses a digest domain that disagrees with its family.
    BodyDomainMismatch {
        record: RecordId,
        expected: DigestDomain,
        actual: DigestDomain,
    },
    /// This build has no complete typed decoder for this admitted family.
    UnsupportedRecordFamily(RecordKind),
    /// A typed reference names no local object in the complete inventory.
    MissingReferencedObject(ContentDigest),
    /// A fail-fast member's settlement claim won, and the objects it binds
    /// are still in its private staging rather than the CAS: recovery (a
    /// resume) must publish them before anything can be reclaimed.
    PendingSettlement(RecordId),
    /// Enumeration and a subsequent stat/load did not agree on one object.
    InventoryChanged(StorageObjectId),
    /// Aggregate payload lengths overflowed the report's integer range.
    PayloadSizeOverflow,
    /// Rebuildable metadata could not be removed before physical deletion.
    IndexDiscard(StoreError),
    /// Removal stopped after some earlier candidates were already deleted.
    RemovalInterrupted {
        identity: StorageObjectId,
        removed_count: usize,
        removed_payload_bytes: u64,
        detail: String,
    },
}

impl fmt::Display for LocalCasReclamationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(
                f,
                "local CAS reclamation could not read complete state: {error}"
            ),
            Self::MalformedRecordBody { kind, detail } => {
                write!(f, "cannot traverse admitted {kind} record: {detail}")
            }
            Self::MalformedEffectiveConfiguration(detail) => {
                write!(f, "cannot traverse effective configuration: {detail}")
            }
            Self::BodyIdentityMismatch { admission, body } => write!(
                f,
                "record body identity {body} disagrees with registry identity {admission}"
            ),
            Self::BodyDomainMismatch {
                record,
                expected,
                actual,
            } => write!(
                f,
                "record {record} body uses digest domain {actual}, expected {expected}"
            ),
            Self::UnsupportedRecordFamily(kind) => write!(
                f,
                "cannot reclaim local CAS while admitted {kind} records lack a typed reference decoder"
            ),
            Self::PendingSettlement(claim) => write!(
                f,
                "cannot reclaim local CAS while settlement claim {claim} awaits publication from \
                 its staging; resume the run first"
            ),
            Self::MissingReferencedObject(digest) => {
                write!(
                    f,
                    "registered history references missing local CAS object {digest}"
                )
            }
            Self::InventoryChanged(identity) => write!(
                f,
                "local CAS inventory changed while examining object {identity}"
            ),
            Self::PayloadSizeOverflow => f.write_str("local CAS payload byte total overflowed"),
            Self::IndexDiscard(error) => {
                write!(
                    f,
                    "cannot discard rebuildable index metadata before removal: {error}"
                )
            }
            Self::RemovalInterrupted {
                identity,
                removed_count,
                removed_payload_bytes,
                detail,
            } => write!(
                f,
                "local CAS removal stopped at {identity} after removing {removed_count} object(s) and {removed_payload_bytes} payload byte(s): {detail}"
            ),
        }
    }
}

impl Error for LocalCasReclamationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) | Self::IndexDiscard(error) => Some(error),
            Self::RemovalInterrupted { .. }
            | Self::MalformedRecordBody { .. }
            | Self::MalformedEffectiveConfiguration(_)
            | Self::BodyIdentityMismatch { .. }
            | Self::BodyDomainMismatch { .. }
            | Self::UnsupportedRecordFamily(_)
            | Self::MissingReferencedObject(_)
            | Self::PendingSettlement(_)
            | Self::InventoryChanged(_)
            | Self::PayloadSizeOverflow => None,
        }
    }
}

impl From<StoreError> for LocalCasReclamationError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct LocalObject {
    digest: ContentDigest,
    payload_bytes: u64,
}

/// Computes a complete, read-only reachability plan over a local object store.
///
/// Every admitted record body is a root; no current-lineage selection or
/// rebuildable content-index entry changes that. All physical objects are
/// enumerated and verified before a candidate is returned. The caller must
/// hold the project's exclusive registry/maintenance lease for the duration
/// so no concurrent admission can appear after the record snapshot.
///
/// # Errors
///
/// Returns a refusal for incomplete or malformed inventory, unsupported
/// record families, invalid record bodies, missing references, or storage
/// failures. No mutation occurs.
pub fn plan_local_cas_reclamation<R: RecordRegistry>(
    content: &ContentStore<LocalObjectStore>,
    registry: &R,
) -> Result<LocalCasReclamationPlan, LocalCasReclamationError> {
    let registered = registry.enumerate(None)?;
    let (objects, by_digest) = verified_local_inventory(content)?;
    let mut pending = VecDeque::new();
    for record in &registered {
        pending.push_back(record.digest());
        let references = decode_record_references(content, *record)?;
        if record.kind() == RecordKind::MemberClaim
            && references
                .iter()
                .any(|digest| !by_digest.contains_key(digest))
        {
            return Err(LocalCasReclamationError::PendingSettlement(record.id()));
        }
        pending.extend(references);
    }

    let mut reachable = HashSet::with_capacity(by_digest.len());
    while let Some(digest) = pending.pop_front() {
        if !by_digest.contains_key(&digest) {
            return Err(LocalCasReclamationError::MissingReferencedObject(digest));
        }
        if !reachable.insert(digest) {
            continue;
        }
        match digest.domain() {
            DigestDomain::Tree => {
                let tree = content.load_tree(&digest)?;
                pending.extend(tree.entries().iter().map(|entry| *entry.child()));
            }
            DigestDomain::EffectiveConfiguration => {
                let bytes = content.load(&digest)?;
                let configuration =
                    EffectiveConfigurationSnapshot::decode(&bytes).map_err(|error| {
                        LocalCasReclamationError::MalformedEffectiveConfiguration(error.to_string())
                    })?;
                pending.extend(
                    configuration
                        .arguments()
                        .into_iter()
                        .flatten()
                        .map(crate::EffectiveArgumentReference::value),
                );
            }
            _ => {}
        }
    }

    let mut candidates = Vec::new();
    for object in &objects {
        if !reachable.contains(&object.digest) {
            candidates.push(LocalCasReclamationCandidate::new(
                object.digest,
                object.payload_bytes,
            ));
        }
    }
    plan_from_candidates(registered.len(), objects.len(), reachable.len(), candidates)
}

pub(super) fn plan_from_candidates(
    record_count: usize,
    object_count: usize,
    reachable_count: usize,
    candidates: Vec<LocalCasReclamationCandidate>,
) -> Result<LocalCasReclamationPlan, LocalCasReclamationError> {
    let candidate_payload_bytes = checked_payload_total(
        candidates
            .iter()
            .map(LocalCasReclamationCandidate::payload_bytes),
    )?;
    Ok(LocalCasReclamationPlan {
        record_count,
        object_count,
        reachable_count,
        candidates,
        candidate_payload_bytes,
    })
}

/// Recomputes reachability under the caller's exclusive registry lease,
/// discards rebuildable index entries, and removes only the newly computed
/// candidates. Any interrupted removal error reports its completed prefix.
///
/// The mutable registry borrow prevents use through this handle during apply;
/// callers must also ensure no other handle or process can mutate the same
/// project. The CLI obtains that guarantee by keeping the durable registry's
/// exclusive metadata-file handle open throughout this operation.
///
/// # Errors
///
/// Returns every planning refusal before physical deletion begins. Index
/// discard failures also precede deletion. A physical removal failure may
/// follow earlier successful removals; the error states their count and
/// payload-byte total.
pub fn apply_local_cas_reclamation<R: RecordRegistry>(
    content: &ContentStore<LocalObjectStore>,
    registry: &mut R,
    index: &dyn ContentIndex,
) -> Result<LocalCasReclamationReport, LocalCasReclamationError> {
    let plan = plan_local_cas_reclamation(content, registry)?;
    // Make every candidate's metadata safely disposable before the first
    // physical deletion. If a later deletion fails, an object left behind is
    // merely unindexed and deterministic placement can rebuild that memo.
    for candidate in plan.candidates() {
        index
            .discard(&ContentDescriptor::whole(candidate.digest()).key())
            .map_err(LocalCasReclamationError::IndexDiscard)?;
    }

    let mut removed_count = 0;
    let mut removed_payload_bytes = 0_u64;
    for candidate in plan.candidates() {
        let identity = physical_identity(&candidate.digest());
        // The complete candidate total was checked while constructing `plan`;
        // every successful prefix is therefore also representable.
        let next_removed_payload_bytes = removed_payload_bytes + candidate.payload_bytes();
        match content.physical_objects().remove(&identity) {
            Ok(true) => {
                removed_count += 1;
                removed_payload_bytes = next_removed_payload_bytes;
            }
            Ok(false) => {
                return Err(LocalCasReclamationError::RemovalInterrupted {
                    identity,
                    removed_count,
                    removed_payload_bytes,
                    detail: "the object disappeared after the complete preflight".to_owned(),
                });
            }
            Err(error) => {
                return Err(LocalCasReclamationError::RemovalInterrupted {
                    identity,
                    removed_count,
                    removed_payload_bytes,
                    detail: error.to_string(),
                });
            }
        }
    }

    Ok(LocalCasReclamationReport {
        record_count: plan.record_count(),
        object_count: plan.object_count(),
        removed_count,
        removed_payload_bytes,
    })
}

fn verified_local_inventory(
    content: &ContentStore<LocalObjectStore>,
) -> Result<(Vec<LocalObject>, HashMap<ContentDigest, u64>), LocalCasReclamationError> {
    let identities = content.physical_objects().stored_identities()?;
    verified_local_inventory_from(content, &identities)
}

pub(super) fn verified_local_inventory_from(
    content: &ContentStore<LocalObjectStore>,
    identities: &[StorageObjectId],
) -> Result<(Vec<LocalObject>, HashMap<ContentDigest, u64>), LocalCasReclamationError> {
    let mut objects = Vec::with_capacity(identities.len());
    let mut by_digest = HashMap::with_capacity(identities.len());
    for identity in identities {
        let digest = digest_from_physical_identity(identity)?;
        let stat = content
            .physical_objects()
            .stat(identity)?
            .ok_or_else(|| LocalCasReclamationError::InventoryChanged(identity.to_owned()))?;
        // Even objects that prove unreachable must be valid content before
        // collection: corruption is not residue and must remain diagnosable.
        content.load(&digest)?;
        let object = LocalObject {
            digest,
            payload_bytes: stat.size_bytes(),
        };
        // Deterministic placement is one-to-one, and the local adapter returns
        // each physical identity once; the map is the per-run lookup index.
        by_digest.insert(digest, object.payload_bytes);
        objects.push(object);
    }
    Ok((objects, by_digest))
}

pub(super) fn checked_payload_total(
    payload_sizes: impl IntoIterator<Item = u64>,
) -> Result<u64, LocalCasReclamationError> {
    payload_sizes
        .into_iter()
        .try_fold(0_u64, |total, payload_bytes| {
            total
                .checked_add(payload_bytes)
                .ok_or(LocalCasReclamationError::PayloadSizeOverflow)
        })
}
