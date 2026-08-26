//! The authoritative definition-revision store.
//!
//! The store keeps three kinds of durable thing beneath the engine-private
//! root, and exactly one of them is mutable:
//!
//! ```text
//! .giwri/lore/revisions/<revision-uuid>.json   immutable authoring events
//! .giwri/lore/rituals/<lineage-uuid>.json      the head pointer, per Ritual
//! .giwri/lore/snapshots/<definition-text-hex>  the exact authored bytes
//! ```
//!
//! Revision records are immutable and identified by observation identity, so
//! writing one that is already stored is an idempotent no-op and writing
//! different bytes under an identity the store already knows is corruption,
//! never an update. The head pointer moves only through a compare-and-set
//! against the revision the caller expected to find, so two authors working
//! from one parent produce sibling revisions instead of overwriting each
//! other.
//!
//! Snapshots are content-addressed under the `definition-text` digest of the
//! whole root document, because an unbound or apocryphal revision has to
//! preserve the definition itself and not merely a digest of it: execution may
//! proceed with unbound lineage; it should not proceed without preserving the
//! definition.
//!
//! # Why one store-wide mutation lock
//!
//! A compare-and-set is only a compare-and-set if nothing can land between the
//! compare and the set. Every mutating operation here —
//! [`LoreStore::track`], [`LoreStore::record_revision`],
//! [`LoreStore::snapshot_unbound`], [`LoreStore::import`], and
//! [`LoreStore::absorb_revision`] — therefore takes one advisory lock on
//! `lore/mutation.lock` and holds it across its whole read-check-write
//! sequence. Read paths take nothing.
//!
//! The granularity is deliberately the coarsest available: one lock for the
//! whole store rather than one per lineage or per record. Definition authoring
//! events are rare — a human edits a Ritual and records it — so there is no
//! throughput to win by finer locking, while a per-lineage scheme would have
//! to reason about lock ordering across the registration and revision files a
//! single operation touches. Correctness first; the store keeps historical
//! facts, and two authors both being told they won is not a fact.

use crate::divergence::{Divergence, RitualStatus};
use crate::lore_error::{LoreError, LoreErrorKind, LoreResult};
use crate::revision_records::{
    BindingStatus, DefinitionRevisionRecord, ProvenanceNote, RegisteredRitual, RevisionOrigin,
};
use crate::store_files::{
    REVISIONS_DIRECTORY, RITUALS_DIRECTORY, SNAPSHOTS_DIRECTORY, StoreFiles, giwri_root_of, joined,
};
use giwri_core::{ContentDigest, DefinitionRevisionId, LogicalPath, WorkflowLineageId};
use giwri_definition::{DocumentIdentity, Name};
use std::path::Path;

/// Whether a record of byte-identical content is an authoring event or a
/// mistake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdenticalContentPolicy {
    /// Refuse: nothing changed, and an unnoticed re-record is usually an
    /// accident.
    Refuse,
    /// Record the authoring event anyway. Deliberate, and legal.
    Record,
}

/// What an import should do with a provenance-incomplete definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportPlan {
    /// Preserve the exact revision and mark it apocryphal: valid, possibly
    /// executable, of uncertain origin, and attached to no established
    /// lineage.
    PreserveApocryphal,
    /// Establish the definition as the root of a new local lineage, tracked at
    /// this path under this name.
    EstablishNewRoot {
        tracked_path: LogicalPath,
        name: Name,
    },
}

/// A tracked Ritual and the root revision that established it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RitualRegistration {
    pub ritual: RegisteredRitual,
    pub root_revision: DefinitionRevisionRecord,
}

/// What an import did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportOutcome {
    /// The exact content identity recovered a revision the store already
    /// holds. Nothing was written: copy/paste transport does not make a known
    /// definition a new historical fact.
    OriginRecovered(Box<DefinitionRevisionRecord>),
    /// A new local lineage was established with this definition at its root.
    RootEstablished(Box<RitualRegistration>),
    /// The exact revision was preserved and marked apocryphal.
    ApocryphalPreserved(Box<DefinitionRevisionRecord>),
}

/// What an audit found: what the store holds, and everything wrong with it.
///
/// The problems are ordinary located store rejections, the same values every
/// other operation reports, so an auditor and an author are told about a
/// broken record in exactly the same words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreAudit {
    /// Revision records that decoded.
    pub revisions: usize,
    /// Tracked-Ritual registrations that decoded.
    pub rituals: usize,
    /// Distinct preserved definitions that were present and verified against
    /// the digest naming them.
    pub snapshots: usize,
    /// Everything the walk found wrong, in the order it was found.
    pub problems: Vec<LoreError>,
}

impl StoreAudit {
    /// Whether the walk found nothing wrong.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }
}

/// The definition-revision store rooted at one project's engine-private
/// subtree.
#[derive(Debug)]
pub struct LoreStore {
    files: StoreFiles,
}

impl LoreStore {
    /// Creates the store layout beneath an engine-private root, or adopts the
    /// layout already there.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnwritableStore`] when a store directory
    /// cannot be created.
    pub fn initialize(giwri_root: &Path) -> LoreResult<Self> {
        let files = StoreFiles::new(giwri_root);
        files.create_directories()?;
        Ok(Self { files })
    }

    /// Opens the store beneath an engine-private root that already has one.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::StoreNotInitialized`] when no store has been
    /// created there.
    pub fn open(giwri_root: &Path) -> LoreResult<Self> {
        let files = StoreFiles::new(giwri_root);
        if files.is_initialized() {
            Ok(Self { files })
        } else {
            Err(LoreError::new(
                giwri_root.display().to_string(),
                LoreErrorKind::StoreNotInitialized,
            ))
        }
    }

    /// Creates the store in the engine-private subtree of a project root.
    ///
    /// # Errors
    ///
    /// As [`Self::initialize`].
    pub fn initialize_project(project_root: &Path) -> LoreResult<Self> {
        Self::initialize(&giwri_root_of(project_root))
    }

    /// Opens the store in the engine-private subtree of a project root.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    pub fn open_project(project_root: &Path) -> LoreResult<Self> {
        Self::open(&giwri_root_of(project_root))
    }

    /// Registers a tracked Ritual and records its root revision.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnidentifiableDocument`] when `text` is not a
    /// Ritual root document, [`LoreErrorKind::RitualAlreadyTracked`] when the
    /// path is already registered, and any store read or write rejection.
    pub fn track(
        &self,
        tracked_path: &LogicalPath,
        name: &Name,
        text: &str,
    ) -> LoreResult<RitualRegistration> {
        let identity = identity_of(tracked_path.as_str(), text)?;
        let _lock = self.files.lock_mutations()?;
        self.establish_root(
            tracked_path,
            name,
            text,
            &identity,
            RevisionOrigin::Registered,
        )
    }

    /// Reports what the store knows about the working definition at
    /// `tracked_path`.
    ///
    /// A registered path reports its head and the two-level divergence of the
    /// working text against it. An unregistered path reports whether the exact
    /// authored bytes recover a revision the store already holds.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnidentifiableDocument`] when `text` is not a
    /// Ritual root document — an unparseable file has no identity to compare —
    /// and any store read rejection.
    pub fn status(&self, tracked_path: &LogicalPath, text: &str) -> LoreResult<RitualStatus> {
        let identity = identity_of(tracked_path.as_str(), text)?;
        match self.registered_ritual(tracked_path)? {
            Some(ritual) => {
                let head = self.revision(ritual.head)?;
                let divergence = Divergence::between(&head, &identity);
                Ok(RitualStatus::Tracked {
                    ritual,
                    head: Box::new(head),
                    divergence,
                })
            }
            None => Ok(RitualStatus::Untracked {
                recovered_origin: self
                    .revision_with_exact_content(identity.definition_text())?
                    .map(Box::new),
                definition_text: identity.definition_text(),
            }),
        }
    }

    /// Records a new revision of a tracked Ritual against the exact revision
    /// the caller expected to find at its head, and moves the head to it.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::RitualNotTracked`] for an unregistered path,
    /// [`LoreErrorKind::ExpectedHeadMismatch`] when the head is not the
    /// expected revision — nothing is written, and the caller may create a
    /// sibling against the head it now sees — [`LoreErrorKind::IdenticalContent`]
    /// when the working text is byte-identical to the head under
    /// [`IdenticalContentPolicy::Refuse`], [`LoreErrorKind::UnidentifiableDocument`]
    /// when `text` is not a document, and any store rejection.
    pub fn record_revision(
        &self,
        tracked_path: &LogicalPath,
        text: &str,
        expected_head: DefinitionRevisionId,
        identical: IdenticalContentPolicy,
    ) -> LoreResult<DefinitionRevisionRecord> {
        let _lock = self.files.lock_mutations()?;
        let ritual = self.require_registered(tracked_path)?;
        if ritual.head != expected_head {
            return Err(LoreError::new(
                ritual_relative(ritual.lineage),
                LoreErrorKind::ExpectedHeadMismatch {
                    expected: expected_head,
                    found: ritual.head,
                },
            ));
        }
        let head = self.revision(ritual.head)?;
        let identity = identity_of(tracked_path.as_str(), text)?;
        if identity.definition_text() == head.definition_text
            && identical == IdenticalContentPolicy::Refuse
        {
            return Err(LoreError::new(
                tracked_path.as_str().to_owned(),
                LoreErrorKind::IdenticalContent,
            ));
        }

        let record = revision_record(
            ritual.lineage,
            vec![expected_head],
            BindingStatus::Bound,
            RevisionOrigin::Authored,
            &identity,
            None,
        );
        self.preserve(&record, text)?;
        self.write_ritual(&RegisteredRitual {
            head: record.revision,
            ..ritual
        })?;
        Ok(record)
    }

    /// Preserves the exact working definition of a tracked Ritual as an
    /// **unbound** revision.
    ///
    /// The revision records the lineage it was taken against without claiming
    /// any parent as trusted, and the head does not move. A raw edit to a
    /// tracked definition is not "no history"; it is history whose attachment
    /// has not been reconciled yet.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::RitualNotTracked`] for an unregistered path,
    /// [`LoreErrorKind::UnidentifiableDocument`] when `text` is not a document,
    /// and any store rejection.
    pub fn snapshot_unbound(
        &self,
        tracked_path: &LogicalPath,
        text: &str,
        note: Option<&ProvenanceNote>,
    ) -> LoreResult<DefinitionRevisionRecord> {
        let _lock = self.files.lock_mutations()?;
        let ritual = self.require_registered(tracked_path)?;
        let identity = identity_of(tracked_path.as_str(), text)?;
        let record = revision_record(
            ritual.lineage,
            Vec::new(),
            BindingStatus::Unbound,
            RevisionOrigin::UnboundSnapshot,
            &identity,
            note,
        );
        self.preserve(&record, text)?;
        Ok(record)
    }

    /// Takes in a definition that arrived without locally verifiable history.
    ///
    /// Exact content identity is consulted first, whatever the plan: a
    /// definition the store already holds recovers its known origin rather
    /// than becoming a second historical fact, because transport is not
    /// provenance.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnidentifiableDocument`] when `text` is not a
    /// document, [`LoreErrorKind::RitualAlreadyTracked`] when a new root would
    /// claim an already-registered path, and any store rejection.
    pub fn import(
        &self,
        text: &str,
        plan: &ImportPlan,
        note: Option<&ProvenanceNote>,
    ) -> LoreResult<ImportOutcome> {
        let identity = identity_of(IMPORT_LOCATION, text)?;
        // Held even for the outcome that writes nothing: consulting exact
        // content identity and acting on the answer is the same
        // read-check-write a record performs, and the answer must not change
        // underneath it.
        let _lock = self.files.lock_mutations()?;
        let recovered = self.revision_with_exact_content(identity.definition_text())?;
        match plan {
            ImportPlan::PreserveApocryphal => {
                self.preserve_apocryphal(text, &identity, note, recovered)
            }
            ImportPlan::EstablishNewRoot { tracked_path, name } => {
                let origin = recovered.map_or(RevisionOrigin::ApocryphalImport, |record| {
                    RevisionOrigin::Recovered(record.revision)
                });
                self.establish_root(tracked_path, name, text, &identity, origin)
                    .map(|registration| ImportOutcome::RootEstablished(Box::new(registration)))
            }
        }
    }

    /// Takes in a revision record copied from elsewhere, together with the
    /// definition it names.
    ///
    /// Copied records reconverge by identity: absorbing a record the store
    /// already holds is a no-op, and absorbing different bytes under an
    /// identity it already holds is corruption.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::SnapshotDigestMismatch`] when `text` is not the
    /// definition the record names,
    /// [`LoreErrorKind::RecordedIdentityMismatch`] when a normalized identity
    /// or the schema version the record declares is not what the definition
    /// actually computes to, [`LoreErrorKind::UnidentifiableDocument`] when
    /// `text` is not a document at all,
    /// [`LoreErrorKind::UnknownParentRevision`] when a parent is not in the
    /// store, [`LoreErrorKind::ConflictingRevisionRecord`] when the identity
    /// already names different bytes, and any store rejection.
    pub fn absorb_revision(&self, record: &DefinitionRevisionRecord, text: &str) -> LoreResult<()> {
        if !record.definition_text.verifies(text.as_bytes()) {
            return Err(LoreError::new(
                snapshot_relative(record.definition_text),
                LoreErrorKind::SnapshotDigestMismatch,
            ));
        }
        verify_recorded_identity(record, text.as_bytes())?;
        let _lock = self.files.lock_mutations()?;
        for parent in &record.parents {
            if self.revision_if_present(*parent)?.is_none() {
                return Err(LoreError::new(
                    revision_relative(record.revision),
                    LoreErrorKind::UnknownParentRevision(*parent),
                ));
            }
        }
        self.preserve(record, text)
    }

    /// The record of one revision.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::MissingRevisionRecord`] when the store holds no
    /// such revision, and any record rejection.
    pub fn revision(&self, revision: DefinitionRevisionId) -> LoreResult<DefinitionRevisionRecord> {
        self.revision_if_present(revision)?.ok_or_else(|| {
            LoreError::new(
                revision_relative(revision),
                LoreErrorKind::MissingRevisionRecord(revision),
            )
        })
    }

    /// Every revision the store holds, in observation-identity order.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnexpectedStoreEntry`] for a file the layout
    /// does not define, and any store or record rejection.
    pub fn revisions(&self) -> LoreResult<Vec<DefinitionRevisionRecord>> {
        let mut records = Vec::new();
        for name in self.files.entry_names(REVISIONS_DIRECTORY)? {
            let revision = revision_id_of_entry(REVISIONS_DIRECTORY, &name)?;
            records.push(self.revision(revision)?);
        }
        Ok(records)
    }

    /// The earliest revision whose exact authored bytes are these, if the
    /// store holds one.
    ///
    /// This is the whole of the store's correspondence machinery, and
    /// deliberately so: exact content identity recovers a known origin, and
    /// nothing weaker than exact identity ever binds lineage.
    ///
    /// # Errors
    ///
    /// As [`Self::revisions`].
    pub fn revision_with_exact_content(
        &self,
        definition_text: ContentDigest,
    ) -> LoreResult<Option<DefinitionRevisionRecord>> {
        Ok(self
            .revisions()?
            .into_iter()
            .find(|record| record.definition_text == definition_text))
    }

    /// The exact authored bytes preserved under a snapshot digest.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::MissingSnapshotPayload`] when the payload is
    /// absent and [`LoreErrorKind::SnapshotDigestMismatch`] when the stored
    /// bytes are not the bytes the digest names.
    pub fn snapshot(&self, definition_text: ContentDigest) -> LoreResult<Vec<u8>> {
        let relative = snapshot_relative(definition_text);
        let bytes = self.files.read(&relative)?.ok_or_else(|| {
            LoreError::new(relative.clone(), LoreErrorKind::MissingSnapshotPayload)
        })?;
        if definition_text.verifies(&bytes) {
            Ok(bytes)
        } else {
            Err(LoreError::new(
                relative,
                LoreErrorKind::SnapshotDigestMismatch,
            ))
        }
    }

    /// The registration tracking `tracked_path`, if there is one.
    ///
    /// # Errors
    ///
    /// As [`Self::registered_rituals`].
    pub fn registered_ritual(
        &self,
        tracked_path: &LogicalPath,
    ) -> LoreResult<Option<RegisteredRitual>> {
        Ok(self
            .registered_rituals()?
            .into_iter()
            .find(|ritual| &ritual.tracked_path == tracked_path))
    }

    /// Every tracked Ritual in the project, in tracked-path order.
    ///
    /// A project may track any number of Rituals. Registrations are keyed by
    /// lineage identity, which never changes, and looked up by tracked path,
    /// which is the handle an author actually has; the store enforces that one
    /// path is tracked at most once.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnexpectedStoreEntry`] for a file the layout
    /// does not define, and any store or record rejection.
    pub fn registered_rituals(&self) -> LoreResult<Vec<RegisteredRitual>> {
        let mut rituals = Vec::new();
        for name in self.files.entry_names(RITUALS_DIRECTORY)? {
            rituals.push(self.registration_of_entry(&name)?);
        }
        rituals.sort_by(|left, right| left.tracked_path.cmp(&right.tracked_path));
        Ok(rituals)
    }

    /// Walks everything the store holds and reports what is wrong with it.
    ///
    /// The audit orchestrates shared trusted primitives rather than
    /// reimplementing their invariants: every keyed record is read through the
    /// same keyed reader ordinary lookups use, every content-addressed
    /// definition is verified through the same snapshot reader, and every
    /// derivable identity claim is validated through the shared semantic
    /// validator. A future Bloodline/Scion/Chronicle verifier will compose
    /// the same layers rather than adding `audit_*` copies.
    ///
    /// The walk collects independent problems — an audit that gave up at the
    /// first broken file would leave the rest of the store unexamined — and
    /// fails the audit operation itself only when a namespace enumeration
    /// cannot complete, because a partial walk cannot claim completeness.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnreadableStore`] when a store directory
    /// cannot be listed at all: that is not a problem *within* the store, it
    /// is the audit being unable to run.
    pub fn audit(&self) -> LoreResult<StoreAudit> {
        let mut audit = StoreAudit::default();
        // Track which snapshots have already been verified (by reference from
        // a revision) and all revision IDs seen for cycle/graph checks.
        let mut examined_snapshots: Vec<ContentDigest> = Vec::new();
        let mut revision_ids: Vec<DefinitionRevisionId> = Vec::new();
        let mut parent_edges: Vec<(DefinitionRevisionId, DefinitionRevisionId)> = Vec::new();

        // --- Revision namespace walk ---
        for name in self.files.entry_names(REVISIONS_DIRECTORY)? {
            match revision_id_of_entry(REVISIONS_DIRECTORY, &name)
                .and_then(|revision| self.revision(revision))
            {
                Err(problem) => audit.problems.push(problem),
                Ok(record) => {
                    audit.revisions += 1;
                    revision_ids.push(record.revision);
                    // Resolve every parent through the ordinary trusted reader.
                    for parent in &record.parents {
                        parent_edges.push((record.revision, *parent));
                        if let Err(problem) = self.revision(*parent) {
                            audit.problems.push(problem);
                        }
                    }
                    // Verify referenced definition through the ordinary
                    // content-addressed reader, deduplicated.
                    if !examined_snapshots.contains(&record.definition_text) {
                        examined_snapshots.push(record.definition_text);
                        match self.snapshot(record.definition_text) {
                            Ok(bytes) => {
                                audit.snapshots += 1;
                                // Verify derivable identity claims through the
                                // shared semantic validator — the same function
                                // absorb_revision calls.
                                if let Err(problem) = verify_recorded_identity(&record, &bytes) {
                                    audit.problems.push(problem);
                                }
                            }
                            Err(problem) => audit.problems.push(problem),
                        }
                    }
                }
            }
        }

        // --- Cycle detection ---
        // A revision-parent cycle is representable in the file format (a
        // record can name any UUID as a parent). Detect cycles using the
        // edges collected above.
        if let Some(cycle_member) = detect_cycle(&revision_ids, &parent_edges) {
            audit.problems.push(LoreError::new(
                revision_relative(cycle_member),
                LoreErrorKind::RevisionParentCycle(cycle_member),
            ));
        }

        // --- Registration namespace walk ---
        for name in self.files.entry_names(RITUALS_DIRECTORY)? {
            match self.registration_of_entry(&name) {
                Err(problem) => audit.problems.push(problem),
                Ok(ritual) => {
                    audit.rituals += 1;
                    // Resolve the transitional M1 head reference through the
                    // ordinary trusted revision reader.
                    if let Err(problem) = self.revision(ritual.head) {
                        audit.problems.push(problem);
                    }
                }
            }
        }

        // --- Snapshot namespace walk ---
        // Enumerate the snapshot namespace independently so valid orphaned
        // preserved values are distinguishable from corrupt content-addressed
        // objects. A preserved snapshot that no revision references is
        // legitimate preservation residue, not corruption.
        for name in self.files.entry_names(SNAPSHOTS_DIRECTORY)? {
            let relative = joined(SNAPSHOTS_DIRECTORY, &name);
            let digest = match snapshot_digest_of_entry(&name) {
                Ok(digest) => digest,
                Err(problem) => {
                    audit.problems.push(problem);
                    continue;
                }
            };
            // Skip snapshots already verified by the revision walk.
            if examined_snapshots.contains(&digest) {
                continue;
            }
            // An unreferenced snapshot: verify its content integrity through
            // the same shared content-addressed reader.
            match self.snapshot(digest) {
                Ok(_) => audit.snapshots += 1,
                Err(problem) => {
                    // Distinguish "corrupt orphan" from "missing referenced
                    // snapshot": this entry exists on disk but fails integrity.
                    // We report it with its actual location.
                    let _ = relative; // location already set by self.snapshot
                    audit.problems.push(problem);
                }
            }
        }

        Ok(audit)
    }

    /// The keyed registration reader: decodes the registration stored under
    /// `name` and proves that the embedded `lineage` agrees with the storage
    /// key before returning it.
    ///
    /// This is the single trusted path every caller — registration listing,
    /// lookup, and exhaustive verification — uses to obtain a registration.
    fn registration_of_entry(&self, name: &str) -> LoreResult<RegisteredRitual> {
        let lineage = lineage_id_of_entry(RITUALS_DIRECTORY, name)?;
        let relative = ritual_relative(lineage);
        let bytes = self.files.read_listed(&relative)?;
        let record = RegisteredRitual::decode(&relative, &bytes)?;
        if record.lineage != lineage {
            return Err(LoreError::new(
                relative,
                LoreErrorKind::StorageKeyMismatch {
                    expected: lineage.to_string(),
                    found: record.lineage.to_string(),
                },
            ));
        }
        Ok(record)
    }

    /// Reports a recovered origin, or preserves the exact revision and marks
    /// it apocryphal.
    fn preserve_apocryphal(
        &self,
        text: &str,
        identity: &DocumentIdentity,
        note: Option<&ProvenanceNote>,
        recovered: Option<DefinitionRevisionRecord>,
    ) -> LoreResult<ImportOutcome> {
        if let Some(record) = recovered {
            return Ok(ImportOutcome::OriginRecovered(Box::new(record)));
        }
        let record = revision_record(
            WorkflowLineageId::generate(),
            Vec::new(),
            BindingStatus::Unbound,
            RevisionOrigin::ApocryphalImport,
            identity,
            note,
        );
        self.preserve(&record, text)?;
        Ok(ImportOutcome::ApocryphalPreserved(Box::new(record)))
    }

    fn establish_root(
        &self,
        tracked_path: &LogicalPath,
        name: &Name,
        text: &str,
        identity: &DocumentIdentity,
        origin: RevisionOrigin,
    ) -> LoreResult<RitualRegistration> {
        if self.registered_ritual(tracked_path)?.is_some() {
            return Err(LoreError::new(
                tracked_path.as_str().to_owned(),
                LoreErrorKind::RitualAlreadyTracked(tracked_path.as_str().to_owned()),
            ));
        }
        let lineage = WorkflowLineageId::generate();
        let root_revision = revision_record(
            lineage,
            Vec::new(),
            BindingStatus::Bound,
            origin,
            identity,
            None,
        );
        let ritual = RegisteredRitual {
            lineage,
            name: name.clone(),
            tracked_path: tracked_path.clone(),
            head: root_revision.revision,
        };
        self.preserve(&root_revision, text)?;
        self.write_ritual(&ritual)?;
        Ok(RitualRegistration {
            ritual,
            root_revision,
        })
    }

    fn require_registered(&self, tracked_path: &LogicalPath) -> LoreResult<RegisteredRitual> {
        self.registered_ritual(tracked_path)?.ok_or_else(|| {
            LoreError::new(
                tracked_path.as_str().to_owned(),
                LoreErrorKind::RitualNotTracked(tracked_path.as_str().to_owned()),
            )
        })
    }

    /// The keyed revision-record reader: decodes the record stored under
    /// `revision` and proves that the embedded `record.revision` agrees with
    /// the storage key before returning it.
    ///
    /// This is the single trusted path every caller — ordinary point lookup,
    /// parent resolution, status reads, absorption conflict checks, and
    /// exhaustive verification — uses to obtain a revision record.
    fn revision_if_present(
        &self,
        revision: DefinitionRevisionId,
    ) -> LoreResult<Option<DefinitionRevisionRecord>> {
        let relative = revision_relative(revision);
        match self.files.read(&relative)? {
            None => Ok(None),
            Some(bytes) => {
                let record = DefinitionRevisionRecord::decode(&relative, &bytes)?;
                if record.revision != revision {
                    return Err(LoreError::new(
                        relative,
                        LoreErrorKind::StorageKeyMismatch {
                            expected: revision.to_string(),
                            found: record.revision.to_string(),
                        },
                    ));
                }
                Ok(Some(record))
            }
        }
    }

    /// Preserves the definition and the immutable record that names it, in
    /// that order: a record never points at bytes the store does not have.
    fn preserve(&self, record: &DefinitionRevisionRecord, text: &str) -> LoreResult<()> {
        self.write_snapshot(record.definition_text, text)?;
        self.write_revision(record)
    }

    fn write_snapshot(&self, definition_text: ContentDigest, text: &str) -> LoreResult<()> {
        let relative = snapshot_relative(definition_text);
        match self.files.read(&relative)? {
            Some(preserved) if preserved == text.as_bytes() => Ok(()),
            Some(_) => Err(LoreError::new(
                relative,
                LoreErrorKind::SnapshotDigestMismatch,
            )),
            None => self.files.write(&relative, text.as_bytes()),
        }
    }

    fn write_revision(&self, record: &DefinitionRevisionRecord) -> LoreResult<()> {
        let relative = revision_relative(record.revision);
        let bytes = record.encode();
        match self.files.read(&relative)? {
            Some(stored) if stored == bytes => Ok(()),
            Some(_) => Err(LoreError::new(
                relative,
                LoreErrorKind::ConflictingRevisionRecord,
            )),
            None => self.files.write(&relative, &bytes),
        }
    }

    fn write_ritual(&self, ritual: &RegisteredRitual) -> LoreResult<()> {
        let relative = ritual_relative(ritual.lineage);
        let bytes = ritual.encode();
        self.files.write(&relative, &bytes)
    }
}

/// The location a rejection of an imported text is reported at: an import has
/// no tracked path to name.
const IMPORT_LOCATION: &str = "import";

fn revision_record(
    lineage: WorkflowLineageId,
    parents: Vec<DefinitionRevisionId>,
    binding: BindingStatus,
    origin: RevisionOrigin,
    identity: &DocumentIdentity,
    note: Option<&ProvenanceNote>,
) -> DefinitionRevisionRecord {
    DefinitionRevisionRecord {
        revision: DefinitionRevisionId::generate(),
        lineage,
        parents,
        binding,
        origin,
        definition_text: identity.definition_text(),
        normalized_definition: identity.normalized_definition(),
        normalized_fault_overlay: identity.normalized_fault_overlay(),
        normalized_run_metadata: identity.normalized_run_metadata(),
        definition_schema_version: giwri_definition::SCHEMA_VERSION.to_owned(),
        provenance_note: note.cloned(),
    }
}

/// The shared `DefinitionRevision` semantic validator: recomputes every
/// derivable identity the record declares and refuses any disagreement.
///
/// This is the single implementation of derivable-identity verification.
/// Both `absorb_revision` and exhaustive verification call this function
/// directly — there is no parallel `audit_*` validator.
///
/// The snapshot digest alone is not enough to trust a record: a record
/// carrying the right bytes but fabricated normalized identities would be
/// absorbed intact and would then answer every later divergence comparison
/// with a lie. Every one of those identities is derivable from the
/// definition, so the store derives them rather than believing them.
///
/// Accepts raw definition bytes (as returned by the snapshot reader) so
/// that the audit path does not need to convert back from `Vec<u8>` to
/// `&str`; the definition must be valid UTF-8 to have an identity at all.
fn verify_recorded_identity(record: &DefinitionRevisionRecord, bytes: &[u8]) -> LoreResult<()> {
    let located = revision_relative(record.revision);
    let text = std::str::from_utf8(bytes).map_err(|_| {
        LoreError::new(
            located.clone(),
            LoreErrorKind::UnidentifiableDocument(
                giwri_definition::DocumentIdentity::compute("")
                    .expect_err("empty text has no identity"),
            ),
        )
    })?;
    let identity = identity_of(&located, text)?;
    let claims = [
        (
            "normalized_definition",
            record.normalized_definition == identity.normalized_definition(),
        ),
        (
            "normalized_fault_overlay",
            record.normalized_fault_overlay == identity.normalized_fault_overlay(),
        ),
        (
            "normalized_run_metadata",
            record.normalized_run_metadata == identity.normalized_run_metadata(),
        ),
        (
            "definition_schema_version",
            record.definition_schema_version == giwri_definition::SCHEMA_VERSION,
        ),
    ];
    for (member, holds) in claims {
        if !holds {
            return Err(LoreError::new(
                format!("{located}:{member}"),
                LoreErrorKind::RecordedIdentityMismatch(member.to_owned()),
            ));
        }
    }
    Ok(())
}

fn identity_of(location: &str, text: &str) -> LoreResult<DocumentIdentity> {
    DocumentIdentity::compute(text)
        .map(|(identity, _)| identity)
        .map_err(|error| {
            LoreError::new(
                location.to_owned(),
                LoreErrorKind::UnidentifiableDocument(error),
            )
        })
}

fn revision_relative(revision: DefinitionRevisionId) -> String {
    joined(REVISIONS_DIRECTORY, &format!("{revision}.json"))
}

fn ritual_relative(lineage: WorkflowLineageId) -> String {
    joined(RITUALS_DIRECTORY, &format!("{lineage}.json"))
}

fn snapshot_relative(definition_text: ContentDigest) -> String {
    joined(SNAPSHOTS_DIRECTORY, &digest_hex(definition_text))
}

/// The bare hex of a digest: a snapshot is addressed by its content alone, and
/// the directory it sits in already names its domain.
fn digest_hex(digest: ContentDigest) -> String {
    const HEX: [char; 16] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ];
    let mut rendered = String::with_capacity(64);
    for byte in digest.bytes() {
        rendered.push(HEX[usize::from(byte >> 4)]);
        rendered.push(HEX[usize::from(byte & 0x0f)]);
    }
    rendered
}

fn unexpected_entry(directory: &str, name: &str) -> LoreError {
    LoreError::new(
        joined(directory, name),
        LoreErrorKind::UnexpectedStoreEntry(name.to_owned()),
    )
}

fn record_stem<'a>(directory: &str, name: &'a str) -> LoreResult<&'a str> {
    name.strip_suffix(".json")
        .ok_or_else(|| unexpected_entry(directory, name))
}

fn revision_id_of_entry(directory: &str, name: &str) -> LoreResult<DefinitionRevisionId> {
    record_stem(directory, name)?
        .parse()
        .map_err(|_| unexpected_entry(directory, name))
}

fn lineage_id_of_entry(directory: &str, name: &str) -> LoreResult<WorkflowLineageId> {
    record_stem(directory, name)?
        .parse()
        .map_err(|_| unexpected_entry(directory, name))
}

/// Parses the bare hex of a snapshot filename back into a `ContentDigest`.
fn snapshot_digest_of_entry(name: &str) -> LoreResult<ContentDigest> {
    // Snapshot filenames are bare hex of a definition-text domain digest.
    // Reconstruct the canonical `domain:algorithm:hex` string so
    // ContentDigest::parse can do domain/algorithm/hex validation.
    let canonical = format!(
        "{}:{}:{name}",
        giwri_core::DigestDomain::DefinitionText,
        giwri_core::DigestAlgorithm::Blake3,
    );
    canonical
        .parse()
        .map_err(|_| unexpected_entry(SNAPSHOTS_DIRECTORY, name))
}

/// Returns the identity of a revision that participates in a parent-reference
/// cycle among the `revision_ids` connected by `parent_edges`, or `None` when
/// the graph is acyclic.
///
/// Only edges between revisions that are both present in the store are
/// considered — a missing parent is already a separate reported problem.
fn detect_cycle(
    revision_ids: &[DefinitionRevisionId],
    parent_edges: &[(DefinitionRevisionId, DefinitionRevisionId)],
) -> Option<DefinitionRevisionId> {
    use std::collections::{HashMap, HashSet};

    // DFS three-color marking: white (unvisited), gray (on stack),
    // black (finished).
    #[derive(Clone, Copy, PartialEq)]
    enum Color {
        White,
        Gray,
        Black,
    }

    // Build adjacency: child -> parents (only those present in the store).
    let present: HashSet<DefinitionRevisionId> = revision_ids.iter().copied().collect();
    let mut children: HashMap<DefinitionRevisionId, Vec<DefinitionRevisionId>> = HashMap::new();
    for &(child, parent) in parent_edges {
        if present.contains(&parent) {
            children.entry(child).or_default().push(parent);
        }
    }

    let mut color: HashMap<DefinitionRevisionId, Color> =
        revision_ids.iter().map(|&id| (id, Color::White)).collect();

    for &start in revision_ids {
        if color[&start] != Color::White {
            continue;
        }
        let mut stack: Vec<(DefinitionRevisionId, bool)> = vec![(start, false)];
        while let Some((node, returning)) = stack.pop() {
            if returning {
                color.insert(node, Color::Black);
                continue;
            }
            if color[&node] == Color::Black {
                continue;
            }
            color.insert(node, Color::Gray);
            // Push a return marker, then push children.
            stack.push((node, true));
            if let Some(parents) = children.get(&node) {
                for &parent in parents {
                    if color.get(&parent) == Some(&Color::Gray) {
                        return Some(parent);
                    }
                    if color.get(&parent) == Some(&Color::White) {
                        stack.push((parent, false));
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::divergence::DivergedDomain;
    use crate::store_files::{ENGINE_STATE_DIRECTORY, MUTATION_LOCK};
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const BASE: &str = concat!(
        "giwri_schema = \"0.0.1\"\n\n",
        "[ritual]\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\"]\n",
    );

    /// An identity rejection to compare a kind against: the text is not a
    /// document, so it has no identity at all.
    fn unidentifiable_document() -> giwri_definition::IdentityError {
        DocumentIdentity::compute("not a document").expect_err("has no identity")
    }

    /// Compares a rejection's kind without depending on a payload the
    /// operating system chose, so the assertion still names the exact kind it
    /// expects.
    #[track_caller]
    fn assert_kind(error: &LoreError, expected: &LoreErrorKind) {
        assert_eq!(
            std::mem::discriminant(error.kind()),
            std::mem::discriminant(expected)
        );
    }

    struct Fixture {
        root: TempDir,
        store: LoreStore,
    }

    impl Fixture {
        fn new() -> Self {
            let root = TempDir::new().expect("a temporary directory");
            let store = LoreStore::initialize_project(root.path()).expect("initializes");
            Self { root, store }
        }

        fn file(&self, relative: &str) -> PathBuf {
            self.root.path().join(ENGINE_STATE_DIRECTORY).join(relative)
        }

        fn track(&self, path: &LogicalPath, text: &str) -> RitualRegistration {
            self.store
                .track(path, &name("ci"), text)
                .expect("tracks the document")
        }
    }

    fn path(value: &str) -> LogicalPath {
        LogicalPath::new(value).expect("a portable path")
    }

    fn name(value: &str) -> Name {
        Name::new(value).expect("an authored name")
    }

    fn note(value: &str) -> ProvenanceNote {
        ProvenanceNote::new(value).expect("a preservable note")
    }

    fn commented() -> String {
        format!("# the pipeline everything else waits on\n{BASE}")
    }

    fn edited() -> String {
        BASE.replace("[\"make\"]", "[\"make\", \"release\"]")
    }

    #[test]
    fn a_store_must_be_initialized_before_it_can_be_opened() {
        let root = TempDir::new().expect("a temporary directory");
        let giwri_root = root.path().join(ENGINE_STATE_DIRECTORY);

        let error = LoreStore::open_project(root.path()).expect_err("nothing is there yet");
        assert_eq!(error.location(), giwri_root.display().to_string());
        assert_eq!(error.kind(), &LoreErrorKind::StoreNotInitialized);

        LoreStore::initialize(&giwri_root).expect("initializes");
        let store = LoreStore::open(&giwri_root).expect("opens what was initialized");
        assert!(store.registered_rituals().expect("lists").is_empty());
        assert!(format!("{store:?}").contains("LoreStore"));
        LoreStore::open_project(root.path()).expect("opens by project root too");
    }

    #[test]
    fn tracking_registers_a_ritual_and_records_its_root_revision() {
        let fixture = Fixture::new();
        let tracked = path("rituals/ci.toml");

        let registration = fixture.track(&tracked, giwri_definition::WORKED_EXAMPLE);
        let root = &registration.root_revision;

        assert_eq!(registration.ritual.head, root.revision);
        assert_eq!(registration.ritual.tracked_path, tracked);
        assert_eq!(registration.ritual.name, name("ci"));
        assert_eq!(root.lineage, registration.ritual.lineage);
        assert_eq!(root.parents, Vec::new());
        assert_eq!(root.binding, BindingStatus::Bound);
        assert_eq!(root.origin, RevisionOrigin::Registered);
        assert_eq!(
            root.definition_schema_version,
            giwri_definition::SCHEMA_VERSION
        );
        assert!(root.normalized_fault_overlay.is_some());
        assert!(root.normalized_run_metadata.is_some());
        assert_eq!(root.provenance_note, None);

        assert_eq!(
            fixture.store.revision(root.revision).expect("reads back"),
            *root
        );
        assert_eq!(
            fixture
                .store
                .snapshot(root.definition_text)
                .expect("the definition is preserved"),
            giwri_definition::WORKED_EXAMPLE.as_bytes()
        );
        assert_eq!(
            fixture.store.registered_ritual(&tracked).expect("looks up"),
            Some(registration.ritual.clone())
        );
    }

    #[test]
    fn a_snapshot_is_addressed_by_the_bare_hex_of_its_digest() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let digest = registration.root_revision.definition_text;
        let hex = digest_hex(digest);

        assert_eq!(hex.len(), 64);
        assert!(digest.to_string().ends_with(&hex));
        assert!(fixture.file(&joined(SNAPSHOTS_DIRECTORY, &hex)).is_file());
    }

    #[test]
    fn one_path_is_tracked_at_most_once() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        fixture.track(&tracked, BASE);

        let error = fixture
            .store
            .track(&tracked, &name("ci"), &edited())
            .expect_err("the path is taken");
        assert_eq!(error.location(), "ci.toml");
        assert_eq!(
            error.kind(),
            &LoreErrorKind::RitualAlreadyTracked("ci.toml".to_owned())
        );
        assert_eq!(fixture.store.revisions().expect("lists").len(), 1);
    }

    #[test]
    fn a_project_may_track_any_number_of_rituals() {
        let fixture = Fixture::new();
        let second = fixture.track(&path("rituals/z.toml"), BASE);
        let first = fixture.track(&path("rituals/a.toml"), &edited());

        assert_eq!(
            fixture.store.registered_rituals().expect("lists"),
            vec![first.ritual.clone(), second.ritual.clone()]
        );
        assert_ne!(first.ritual.lineage, second.ritual.lineage);
        assert_eq!(
            fixture
                .store
                .registered_ritual(&path("rituals/absent.toml"))
                .expect("looks up"),
            None
        );
    }

    #[test]
    fn a_tracked_document_reports_two_level_divergence_against_its_head() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);

        for (text, expected) in [
            (BASE.to_owned(), Divergence::Clean),
            (commented(), Divergence::TextuallyDiverged),
            (
                edited(),
                Divergence::SemanticallyDiverged(vec![DivergedDomain::Ritual]),
            ),
        ] {
            assert_eq!(
                fixture.store.status(&tracked, &text).expect("reports"),
                RitualStatus::Tracked {
                    ritual: registration.ritual.clone(),
                    head: Box::new(registration.root_revision.clone()),
                    divergence: expected,
                }
            );
        }
    }

    #[test]
    fn an_untracked_document_recovers_a_known_origin_by_exact_content() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let elsewhere = path("copied/ci.toml");

        let recognized = fixture.store.status(&elsewhere, BASE).expect("reports");
        assert_eq!(
            recognized,
            RitualStatus::Untracked {
                recovered_origin: Some(Box::new(registration.root_revision.clone())),
                definition_text: registration.root_revision.definition_text,
            }
        );

        let unknown = ContentDigest::compute(
            giwri_core::DigestDomain::DefinitionText,
            edited().as_bytes(),
        );
        assert_ne!(unknown, registration.root_revision.definition_text);
        assert_eq!(
            fixture
                .store
                .status(&elsewhere, &edited())
                .expect("reports"),
            RitualStatus::Untracked {
                recovered_origin: None,
                definition_text: unknown,
            }
        );
    }

    #[test]
    fn a_document_with_no_identity_cannot_be_reported_on_or_recorded() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);

        for error in [
            fixture
                .store
                .status(&tracked, "not a document")
                .expect_err("no identity"),
            fixture
                .store
                .record_revision(
                    &tracked,
                    "not a document",
                    registration.ritual.head,
                    IdenticalContentPolicy::Refuse,
                )
                .expect_err("no identity"),
            fixture
                .store
                .snapshot_unbound(&tracked, "not a document", None)
                .expect_err("no identity"),
        ] {
            assert_eq!(error.location(), "ci.toml");
            assert_kind(
                &error,
                &LoreErrorKind::UnidentifiableDocument(unidentifiable_document()),
            );
        }

        let imported = fixture
            .store
            .import("not a document", &ImportPlan::PreserveApocryphal, None)
            .expect_err("no identity");
        assert_eq!(imported.location(), "import");
        assert_kind(
            &imported,
            &LoreErrorKind::UnidentifiableDocument(unidentifiable_document()),
        );
    }

    #[test]
    fn recording_creates_an_authoring_event_and_moves_the_head() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);

        let record = fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records");

        assert_eq!(record.parents, vec![registration.ritual.head]);
        assert_eq!(record.binding, BindingStatus::Bound);
        assert_eq!(record.origin, RevisionOrigin::Authored);
        assert_eq!(record.lineage, registration.ritual.lineage);
        assert_ne!(record.revision, registration.ritual.head);
        assert_eq!(
            fixture
                .store
                .registered_ritual(&tracked)
                .expect("looks up")
                .expect("is tracked")
                .head,
            record.revision
        );
        assert_eq!(fixture.store.revisions().expect("lists").len(), 2);
        assert_eq!(
            fixture.store.status(&tracked, &edited()).expect("reports"),
            RitualStatus::Tracked {
                ritual: RegisteredRitual {
                    head: record.revision,
                    ..registration.ritual
                },
                head: Box::new(record.clone()),
                divergence: Divergence::Clean,
            }
        );
    }

    #[test]
    fn a_stale_expected_head_is_refused_and_changes_nothing() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let stale = registration.ritual.head;
        let winner = fixture
            .store
            .record_revision(&tracked, &edited(), stale, IdenticalContentPolicy::Refuse)
            .expect("the first author records");

        let error = fixture
            .store
            .record_revision(
                &tracked,
                &commented(),
                stale,
                IdenticalContentPolicy::Refuse,
            )
            .expect_err("the second author is working from a stale head");

        assert_eq!(
            error.location(),
            ritual_relative(registration.ritual.lineage)
        );
        assert_eq!(
            error.kind(),
            &LoreErrorKind::ExpectedHeadMismatch {
                expected: stale,
                found: winner.revision,
            }
        );
        assert_eq!(fixture.store.revisions().expect("lists").len(), 2);
        assert_eq!(
            fixture
                .store
                .registered_ritual(&tracked)
                .expect("looks up")
                .expect("is tracked")
                .head,
            winner.revision
        );

        let sibling = fixture
            .store
            .record_revision(
                &tracked,
                &commented(),
                winner.revision,
                IdenticalContentPolicy::Refuse,
            )
            .expect("the second author creates a sibling against the head it now sees");
        assert_eq!(sibling.parents, vec![winner.revision]);
    }

    #[test]
    fn an_identical_record_must_be_deliberate() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);

        let error = fixture
            .store
            .record_revision(
                &tracked,
                BASE,
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect_err("nothing changed");
        assert_eq!(error.location(), "ci.toml");
        assert_eq!(error.kind(), &LoreErrorKind::IdenticalContent);
        assert_eq!(fixture.store.revisions().expect("lists").len(), 1);

        let deliberate = fixture
            .store
            .record_revision(
                &tracked,
                BASE,
                registration.ritual.head,
                IdenticalContentPolicy::Record,
            )
            .expect("an authoring event for identical content is legal when explicit");
        assert_eq!(
            deliberate.definition_text,
            registration.root_revision.definition_text
        );
        assert_eq!(fixture.store.revisions().expect("lists").len(), 2);
    }

    #[test]
    fn an_unregistered_path_has_nothing_to_record_or_snapshot_against() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");

        for error in [
            fixture
                .store
                .record_revision(
                    &tracked,
                    BASE,
                    DefinitionRevisionId::generate(),
                    IdenticalContentPolicy::Refuse,
                )
                .expect_err("nothing is tracked here"),
            fixture
                .store
                .snapshot_unbound(&tracked, BASE, None)
                .expect_err("nothing is tracked here"),
        ] {
            assert_eq!(error.location(), "ci.toml");
            assert_eq!(
                error.kind(),
                &LoreErrorKind::RitualNotTracked("ci.toml".to_owned())
            );
        }
    }

    #[test]
    fn a_raw_edit_can_be_preserved_as_an_unbound_revision_without_moving_the_head() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);

        let preserved = fixture
            .store
            .snapshot_unbound(&tracked, &edited(), Some(&note("raw edit, unreconciled")))
            .expect("preserves the exact definition");

        assert_eq!(preserved.binding, BindingStatus::Unbound);
        assert_eq!(preserved.origin, RevisionOrigin::UnboundSnapshot);
        assert_eq!(preserved.parents, Vec::new());
        assert_eq!(preserved.lineage, registration.ritual.lineage);
        assert_eq!(
            preserved.provenance_note,
            Some(note("raw edit, unreconciled"))
        );
        assert_eq!(
            fixture
                .store
                .registered_ritual(&tracked)
                .expect("looks up")
                .expect("is tracked")
                .head,
            registration.ritual.head,
            "the head does not move"
        );
        assert_eq!(
            fixture
                .store
                .snapshot(preserved.definition_text)
                .expect("the definition itself is preserved"),
            edited().as_bytes()
        );
    }

    #[test]
    fn an_unknown_definition_is_preserved_as_an_apocryphal_unbound_revision() {
        let fixture = Fixture::new();

        let outcome = fixture
            .store
            .import(
                BASE,
                &ImportPlan::PreserveApocryphal,
                Some(&note("pasted from another organization")),
            )
            .expect("imports");

        let stored = fixture.store.revisions().expect("lists");
        let record = stored.first().expect("one revision was preserved");
        assert_eq!(stored.len(), 1);
        assert_eq!(
            outcome,
            ImportOutcome::ApocryphalPreserved(Box::new(record.clone()))
        );
        assert_eq!(record.binding, BindingStatus::Unbound);
        assert_eq!(record.origin, RevisionOrigin::ApocryphalImport);
        assert!(record.parents.is_empty());
        assert_eq!(
            record.provenance_note,
            Some(note("pasted from another organization"))
        );
        assert!(
            fixture
                .store
                .registered_rituals()
                .expect("lists")
                .is_empty(),
            "an apocryphal import registers no tracked Ritual"
        );
        assert_eq!(
            fixture
                .store
                .snapshot(record.definition_text)
                .expect("preserved"),
            BASE.as_bytes()
        );
    }

    #[test]
    fn transport_never_turns_a_known_definition_into_a_new_historical_fact() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);

        let outcome = fixture
            .store
            .import(BASE, &ImportPlan::PreserveApocryphal, None)
            .expect("imports");

        assert_eq!(
            outcome,
            ImportOutcome::OriginRecovered(Box::new(registration.root_revision))
        );
        assert_eq!(fixture.store.revisions().expect("lists").len(), 1);
    }

    #[test]
    fn an_import_may_establish_a_new_local_lineage_root() {
        let fixture = Fixture::new();
        let tracked = path("imported/ci.toml");

        let outcome = fixture
            .store
            .import(
                BASE,
                &ImportPlan::EstablishNewRoot {
                    tracked_path: tracked.clone(),
                    name: name("imported-ci"),
                },
                None,
            )
            .expect("imports");

        let ritual = fixture
            .store
            .registered_ritual(&tracked)
            .expect("looks up")
            .expect("the import registered it");
        let root_revision = fixture.store.revision(ritual.head).expect("reads the root");
        assert_eq!(
            outcome,
            ImportOutcome::RootEstablished(Box::new(RitualRegistration {
                ritual: ritual.clone(),
                root_revision: root_revision.clone(),
            }))
        );
        assert_eq!(root_revision.origin, RevisionOrigin::ApocryphalImport);
        assert_eq!(root_revision.binding, BindingStatus::Bound);
        assert_eq!(ritual.name, name("imported-ci"));
    }

    #[test]
    fn a_root_established_from_recognized_content_records_the_origin_it_recovered() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);

        let outcome = fixture
            .store
            .import(
                BASE,
                &ImportPlan::EstablishNewRoot {
                    tracked_path: path("second/ci.toml"),
                    name: name("second-ci"),
                },
                None,
            )
            .expect("imports");

        let ritual = fixture
            .store
            .registered_ritual(&path("second/ci.toml"))
            .expect("looks up")
            .expect("the import registered it");
        let root_revision = fixture.store.revision(ritual.head).expect("reads the root");
        assert_eq!(
            outcome,
            ImportOutcome::RootEstablished(Box::new(RitualRegistration {
                ritual: ritual.clone(),
                root_revision: root_revision.clone(),
            }))
        );
        assert_eq!(
            root_revision.origin,
            RevisionOrigin::Recovered(registration.root_revision.revision)
        );
        assert_ne!(
            ritual.lineage, registration.ritual.lineage,
            "a recovered origin is evidence, not an attachment to the lineage"
        );
    }

    #[test]
    fn a_new_root_cannot_claim_an_already_tracked_path() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        fixture.track(&tracked, BASE);

        let error = fixture
            .store
            .import(
                &edited(),
                &ImportPlan::EstablishNewRoot {
                    tracked_path: tracked,
                    name: name("ci"),
                },
                None,
            )
            .expect_err("the path is taken");

        assert_eq!(
            error.kind(),
            &LoreErrorKind::RitualAlreadyTracked("ci.toml".to_owned())
        );
    }

    #[test]
    fn a_copied_record_merges_idempotently_by_identity() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let copy = registration.root_revision.clone();
        let child = fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records");

        fixture
            .store
            .absorb_revision(&copy, BASE)
            .expect("absorbing a record the store already holds changes nothing");
        assert_eq!(fixture.store.revisions().expect("lists").len(), 2);

        let elsewhere = Fixture::new();
        elsewhere
            .store
            .absorb_revision(&copy, BASE)
            .expect("a copied record carries its own identity");
        elsewhere
            .store
            .absorb_revision(&child, &edited())
            .expect("its child follows, with its parent already known");
        assert_eq!(
            elsewhere.store.revision(copy.revision).expect("reads"),
            copy
        );
        assert_eq!(
            elsewhere.store.revision(child.revision).expect("reads"),
            child
        );
    }

    #[test]
    fn different_bytes_under_a_known_identity_are_store_corruption() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let forged = DefinitionRevisionRecord {
            provenance_note: Some(note("not what was recorded")),
            ..registration.root_revision.clone()
        };

        let error = fixture
            .store
            .absorb_revision(&forged, BASE)
            .expect_err("a revision identity names one record forever");

        assert_eq!(
            error.location(),
            revision_relative(registration.root_revision.revision)
        );
        assert_eq!(error.kind(), &LoreErrorKind::ConflictingRevisionRecord);
    }

    #[test]
    fn a_copied_record_must_arrive_with_the_definition_it_names() {
        let fixture = Fixture::new();
        let registration = Fixture::new().track(&path("ci.toml"), BASE);
        let record = registration.root_revision;

        let error = fixture
            .store
            .absorb_revision(&record, &edited())
            .expect_err("that is not the definition this record names");
        assert_eq!(error.location(), snapshot_relative(record.definition_text));
        assert_eq!(error.kind(), &LoreErrorKind::SnapshotDigestMismatch);
    }

    #[test]
    fn a_copied_record_may_not_claim_a_parent_the_store_never_saw() {
        let fixture = Fixture::new();
        let orphan = DefinitionRevisionRecord {
            parents: vec![DefinitionRevisionId::generate()],
            ..Fixture::new().track(&path("ci.toml"), BASE).root_revision
        };

        let error = fixture
            .store
            .absorb_revision(&orphan, BASE)
            .expect_err("the parent is unknown here");

        assert_eq!(error.location(), revision_relative(orphan.revision));
        assert_eq!(
            error.kind(),
            &LoreErrorKind::UnknownParentRevision(orphan.parents[0])
        );
    }

    #[test]
    fn an_unknown_revision_and_an_unpreserved_definition_are_named_exactly() {
        let fixture = Fixture::new();
        let revision = DefinitionRevisionId::generate();
        let digest =
            ContentDigest::compute(giwri_core::DigestDomain::DefinitionText, b"never preserved");

        let missing = fixture.store.revision(revision).expect_err("not here");
        assert_eq!(missing.location(), revision_relative(revision));
        assert_eq!(
            missing.kind(),
            &LoreErrorKind::MissingRevisionRecord(revision)
        );

        let absent = fixture.store.snapshot(digest).expect_err("not here");
        assert_eq!(absent.location(), snapshot_relative(digest));
        assert_eq!(absent.kind(), &LoreErrorKind::MissingSnapshotPayload);
    }

    #[test]
    fn a_snapshot_that_does_not_verify_is_an_integrity_failure() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let relative = snapshot_relative(registration.root_revision.definition_text);
        fs::write(fixture.file(&relative), b"something else entirely").expect("corrupts it");

        let reading = fixture
            .store
            .snapshot(registration.root_revision.definition_text)
            .expect_err("the bytes are not what the digest names");
        assert_eq!(reading.location(), relative);
        assert_eq!(reading.kind(), &LoreErrorKind::SnapshotDigestMismatch);

        let preserving = fixture
            .store
            .snapshot_unbound(&tracked, BASE, None)
            .expect_err("the store will not preserve over a corrupted payload");
        assert_eq!(preserving.location(), relative);
        assert_eq!(preserving.kind(), &LoreErrorKind::SnapshotDigestMismatch);
    }

    #[test]
    fn a_garbled_record_file_is_rejected_where_it_is_read() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let relative = revision_relative(registration.root_revision.revision);
        fs::write(fixture.file(&relative), br#"{"revision":"#).expect("truncates it");

        let error = fixture
            .store
            .revision(registration.root_revision.revision)
            .expect_err("a truncated record is not a record");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::MalformedRecordBytes(String::new()));
    }

    #[test]
    fn a_garbled_registration_file_is_rejected_where_it_is_read() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let relative = ritual_relative(registration.ritual.lineage);
        fs::write(fixture.file(&relative), b"nonsense").expect("garbles it");

        let error = fixture
            .store
            .registered_rituals()
            .expect_err("a garbled registration is not a registration");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::MalformedRecordBytes(String::new()));
    }

    #[test]
    fn a_registration_that_cannot_be_read_is_a_located_store_error() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let relative = ritual_relative(registration.ritual.lineage);
        fs::remove_file(fixture.file(&relative)).expect("removes the record");
        fs::create_dir(fixture.file(&relative)).expect("puts a directory in its place");

        let error = fixture
            .store
            .registered_rituals()
            .expect_err("a directory is not a registration");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::UnreadableStore(String::new()));
    }

    #[test]
    fn the_store_layout_admits_no_entries_it_does_not_define() {
        let fixture = Fixture::new();
        fixture.track(&path("ci.toml"), BASE);

        for (directory, name) in [
            (REVISIONS_DIRECTORY, "notes.txt"),
            (REVISIONS_DIRECTORY, "not-a-uuid.json"),
            (RITUALS_DIRECTORY, "notes.txt"),
            (RITUALS_DIRECTORY, "not-a-uuid.json"),
        ] {
            let relative = joined(directory, name);
            fs::write(fixture.file(&relative), b"{}").expect("writes a stray file");

            let error = if directory == REVISIONS_DIRECTORY {
                fixture.store.revisions().expect_err("the layout is closed")
            } else {
                fixture
                    .store
                    .registered_rituals()
                    .expect_err("the layout is closed")
            };
            assert_eq!(error.location(), relative);
            assert_eq!(
                error.kind(),
                &LoreErrorKind::UnexpectedStoreEntry(name.to_owned())
            );
            fs::remove_file(fixture.file(&relative)).expect("removes the stray file");
        }
    }

    #[test]
    fn an_engine_root_that_is_not_a_directory_cannot_hold_a_store() {
        let root = TempDir::new().expect("a temporary directory");
        fs::write(root.path().join(ENGINE_STATE_DIRECTORY), b"not a directory")
            .expect("a file in the way");

        let error =
            LoreStore::initialize_project(root.path()).expect_err("nothing can be created there");
        assert_kind(&error, &LoreErrorKind::UnwritableStore(String::new()));
    }

    #[test]
    fn tracking_refuses_a_text_that_is_not_a_document() {
        let fixture = Fixture::new();

        let error = fixture
            .store
            .track(&path("ci.toml"), &name("ci"), "not a document")
            .expect_err("there is no identity to register");

        assert_eq!(error.location(), "ci.toml");
        assert_kind(
            &error,
            &LoreErrorKind::UnidentifiableDocument(unidentifiable_document()),
        );
    }

    #[test]
    fn a_stray_registration_entry_is_reported_wherever_registrations_are_read() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let stray = joined(RITUALS_DIRECTORY, "notes.txt");
        fs::write(fixture.file(&stray), b"{}").expect("writes a stray file");

        for error in [
            fixture
                .store
                .status(&tracked, BASE)
                .expect_err("the registrations cannot be read"),
            fixture
                .store
                .record_revision(
                    &tracked,
                    &edited(),
                    registration.ritual.head,
                    IdenticalContentPolicy::Refuse,
                )
                .expect_err("the registrations cannot be read"),
            fixture
                .store
                .track(&path("second.toml"), &name("second"), BASE)
                .expect_err("the registrations cannot be read"),
            fixture
                .store
                .registered_ritual(&tracked)
                .expect_err("the registrations cannot be read"),
            fixture
                .store
                .snapshot_unbound(&tracked, &edited(), None)
                .expect_err("the registrations cannot be read"),
        ] {
            assert_eq!(error.location(), stray);
            assert_eq!(
                error.kind(),
                &LoreErrorKind::UnexpectedStoreEntry("notes.txt".to_owned())
            );
        }

        fs::remove_file(fixture.file(&stray)).expect("removes the stray file");
        fs::remove_dir_all(fixture.file(RITUALS_DIRECTORY)).expect("removes the directory");
        let error = fixture
            .store
            .registered_rituals()
            .expect_err("there is no directory to list");
        assert_kind(&error, &LoreErrorKind::UnreadableStore(String::new()));
    }

    #[test]
    fn a_stray_revision_entry_is_reported_wherever_revisions_are_read() {
        let fixture = Fixture::new();
        fixture.track(&path("ci.toml"), BASE);
        let stray = joined(REVISIONS_DIRECTORY, "notes.txt");
        fs::write(fixture.file(&stray), b"{}").expect("writes a stray file");
        let digest = ContentDigest::compute(
            giwri_core::DigestDomain::DefinitionText,
            edited().as_bytes(),
        );

        for error in [
            fixture
                .store
                .status(&path("elsewhere.toml"), &edited())
                .expect_err("the revisions cannot be read"),
            fixture
                .store
                .import(&edited(), &ImportPlan::PreserveApocryphal, None)
                .expect_err("the revisions cannot be read"),
            fixture
                .store
                .revision_with_exact_content(digest)
                .expect_err("the revisions cannot be read"),
        ] {
            assert_eq!(error.location(), stray);
            assert_eq!(
                error.kind(),
                &LoreErrorKind::UnexpectedStoreEntry("notes.txt".to_owned())
            );
        }

        fs::remove_file(fixture.file(&stray)).expect("removes the stray file");
        fs::remove_dir_all(fixture.file(REVISIONS_DIRECTORY)).expect("removes the directory");
        let error = fixture
            .store
            .revisions()
            .expect_err("there is no directory to list");
        assert_kind(&error, &LoreErrorKind::UnreadableStore(String::new()));
    }

    #[test]
    fn a_garbled_revision_is_reported_while_the_revisions_are_walked() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let relative = revision_relative(registration.root_revision.revision);
        fs::write(fixture.file(&relative), b"nonsense").expect("garbles it");

        let error = fixture.store.revisions().expect_err("that is not a record");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::MalformedRecordBytes(String::new()));
    }

    #[test]
    fn a_head_whose_record_is_gone_is_reported_where_the_head_is_read() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let relative = revision_relative(registration.ritual.head);
        fs::remove_file(fixture.file(&relative)).expect("removes the head record");

        for error in [
            fixture
                .store
                .status(&tracked, BASE)
                .expect_err("the head is gone"),
            fixture
                .store
                .record_revision(
                    &tracked,
                    &edited(),
                    registration.ritual.head,
                    IdenticalContentPolicy::Refuse,
                )
                .expect_err("the head is gone"),
        ] {
            assert_eq!(error.location(), relative);
            assert_eq!(
                error.kind(),
                &LoreErrorKind::MissingRevisionRecord(registration.ritual.head)
            );
        }
    }

    #[test]
    fn no_write_preserves_a_definition_over_a_corrupted_snapshot() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let digest = ContentDigest::compute(
            giwri_core::DigestDomain::DefinitionText,
            edited().as_bytes(),
        );
        let relative = snapshot_relative(digest);
        fs::write(fixture.file(&relative), b"something else entirely").expect("corrupts it");

        let error = fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect_err("the preserved bytes are not the bytes the digest names");
        assert_eq!(error.location(), relative);
        assert_eq!(error.kind(), &LoreErrorKind::SnapshotDigestMismatch);

        let elsewhere = Fixture::new();
        fs::write(
            elsewhere.file(&snapshot_relative(
                registration.root_revision.definition_text,
            )),
            b"something else entirely",
        )
        .expect("corrupts it");
        for error in [
            elsewhere
                .store
                .track(&tracked, &name("ci"), BASE)
                .expect_err("the preserved bytes are not the bytes the digest names"),
            elsewhere
                .store
                .import(BASE, &ImportPlan::PreserveApocryphal, None)
                .expect_err("the preserved bytes are not the bytes the digest names"),
        ] {
            assert_eq!(error.kind(), &LoreErrorKind::SnapshotDigestMismatch);
        }
    }

    #[test]
    fn a_snapshot_path_that_cannot_be_read_is_reported_reading_and_writing() {
        let fixture = Fixture::new();
        let digest =
            ContentDigest::compute(giwri_core::DigestDomain::DefinitionText, BASE.as_bytes());
        let relative = snapshot_relative(digest);
        fs::create_dir(fixture.file(&relative)).expect("a directory in the way");

        let reading = fixture
            .store
            .snapshot(digest)
            .expect_err("a directory is not a snapshot");
        assert_eq!(reading.location(), relative);
        assert_kind(&reading, &LoreErrorKind::UnreadableStore(String::new()));

        let writing = fixture
            .store
            .track(&path("ci.toml"), &name("ci"), BASE)
            .expect_err("a directory is not a snapshot");
        assert_eq!(writing.location(), relative);
        assert_kind(&writing, &LoreErrorKind::UnreadableStore(String::new()));
    }

    #[test]
    fn a_revision_path_that_cannot_be_read_is_reported_where_it_is_absorbed() {
        let fixture = Fixture::new();
        let record = Fixture::new().track(&path("ci.toml"), BASE).root_revision;
        let relative = revision_relative(record.revision);
        fs::create_dir(fixture.file(&relative)).expect("a directory in the way");

        for error in [
            fixture
                .store
                .absorb_revision(&record, BASE)
                .expect_err("a directory is not a record"),
            fixture
                .store
                .revision(record.revision)
                .expect_err("a directory is not a record"),
        ] {
            assert_eq!(error.location(), relative);
            assert_kind(&error, &LoreErrorKind::UnreadableStore(String::new()));
        }
    }

    #[test]
    fn a_garbled_parent_record_is_reported_where_the_parent_is_checked() {
        let source = Fixture::new();
        let tracked = path("ci.toml");
        let registration = source.track(&tracked, BASE);
        let child = source
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records");

        let fixture = Fixture::new();
        let relative = revision_relative(registration.root_revision.revision);
        fs::write(fixture.file(&relative), b"nonsense").expect("garbles the parent");

        let error = fixture
            .store
            .absorb_revision(&child, &edited())
            .expect_err("the parent is not a record");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::MalformedRecordBytes(String::new()));
    }

    /// The head pointer and a new registration are both written by renaming a
    /// staged file into the registrations directory, which a directory the
    /// process cannot write refuses.
    #[cfg(unix)]
    #[test]
    fn a_registrations_directory_that_cannot_be_written_stops_the_head_from_moving() {
        use std::os::unix::fs::PermissionsExt as _;

        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let rituals = fixture.file(RITUALS_DIRECTORY);
        fs::set_permissions(&rituals, fs::Permissions::from_mode(0o555))
            .expect("makes the directory unwritable");

        let moving = fixture.store.record_revision(
            &tracked,
            &edited(),
            registration.ritual.head,
            IdenticalContentPolicy::Refuse,
        );
        let establishing = fixture
            .store
            .track(&path("second.toml"), &name("second"), &commented());

        fs::set_permissions(&rituals, fs::Permissions::from_mode(0o755))
            .expect("restores the directory");

        for error in [
            moving.expect_err("the head cannot be written"),
            establishing.expect_err("the registration cannot be written"),
        ] {
            assert_kind(&error, &LoreErrorKind::UnwritableStore(String::new()));
        }
    }

    #[test]
    fn every_mutation_goes_through_the_store_wide_lock_and_no_read_path_does() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let copied = Fixture::new()
            .track(&path("elsewhere.toml"), &commented())
            .root_revision;
        assert!(
            fixture.file(MUTATION_LOCK).is_file(),
            "tracking already took the lock"
        );

        // With the lock unobtainable, every operation that takes it fails at
        // the lock and nothing else: proof of which operations take it.
        fs::remove_file(fixture.file(MUTATION_LOCK)).expect("removes the lock file");
        fs::create_dir(fixture.file(MUTATION_LOCK)).expect("a directory in its place");

        for error in [
            fixture
                .store
                .track(&path("second.toml"), &name("second"), BASE)
                .expect_err("track mutates"),
            fixture
                .store
                .record_revision(
                    &tracked,
                    &edited(),
                    registration.ritual.head,
                    IdenticalContentPolicy::Refuse,
                )
                .expect_err("record mutates"),
            fixture
                .store
                .snapshot_unbound(&tracked, &edited(), None)
                .expect_err("snapshot mutates"),
            fixture
                .store
                .import(&edited(), &ImportPlan::PreserveApocryphal, None)
                .expect_err("import mutates"),
            fixture
                .store
                .absorb_revision(&copied, &commented())
                .expect_err("absorbing mutates"),
        ] {
            assert_eq!(error.location(), MUTATION_LOCK);
            assert_kind(&error, &LoreErrorKind::UnwritableStore(String::new()));
        }

        fixture
            .store
            .status(&tracked, BASE)
            .expect("reporting takes no lock");
        fixture.store.revisions().expect("listing takes no lock");
        fixture.store.audit().expect("auditing takes no lock");
    }

    #[test]
    fn a_copied_record_may_not_declare_an_identity_its_definition_does_not_have() {
        let fixture = Fixture::new();
        let genuine = Fixture::new()
            .track(&path("ci.toml"), giwri_definition::WORKED_EXAMPLE)
            .root_revision;
        let unrelated = Fixture::new().track(&path("ci.toml"), BASE).root_revision;

        let forgeries = [
            (
                "normalized_definition",
                DefinitionRevisionRecord {
                    normalized_definition: unrelated.normalized_definition,
                    ..genuine.clone()
                },
            ),
            (
                "normalized_fault_overlay",
                DefinitionRevisionRecord {
                    normalized_fault_overlay: None,
                    ..genuine.clone()
                },
            ),
            (
                "normalized_run_metadata",
                DefinitionRevisionRecord {
                    normalized_run_metadata: None,
                    ..genuine.clone()
                },
            ),
            (
                "definition_schema_version",
                DefinitionRevisionRecord {
                    definition_schema_version: "9.9.9".to_owned(),
                    ..genuine.clone()
                },
            ),
        ];

        for (member, forged) in forgeries {
            let error = fixture
                .store
                .absorb_revision(&forged, giwri_definition::WORKED_EXAMPLE)
                .expect_err("a record's identities are recomputed, never believed");
            assert_eq!(
                error.location(),
                format!("{}:{member}", revision_relative(genuine.revision))
            );
            assert_eq!(
                error.kind(),
                &LoreErrorKind::RecordedIdentityMismatch(member.to_owned())
            );
        }

        assert!(
            fixture.store.revisions().expect("lists").is_empty(),
            "no forgery was preserved"
        );
        fixture
            .store
            .absorb_revision(&genuine, giwri_definition::WORKED_EXAMPLE)
            .expect("the genuine record recomputes to exactly what it declares");
    }

    #[test]
    fn a_copied_record_whose_definition_is_not_a_document_has_no_identity_to_check() {
        let fixture = Fixture::new();
        let record = DefinitionRevisionRecord {
            definition_text: ContentDigest::compute(
                giwri_core::DigestDomain::DefinitionText,
                b"not a document",
            ),
            ..Fixture::new().track(&path("ci.toml"), BASE).root_revision
        };

        let error = fixture
            .store
            .absorb_revision(&record, "not a document")
            .expect_err("the bytes verify, and are still not a definition");

        assert_eq!(error.location(), revision_relative(record.revision));
        assert_kind(
            &error,
            &LoreErrorKind::UnidentifiableDocument(unidentifiable_document()),
        );
    }

    #[test]
    fn an_audit_of_a_sound_store_counts_exactly_what_it_holds() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let child = fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records");
        fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                child.revision,
                IdenticalContentPolicy::Record,
            )
            .expect("a deliberate identical record shares one preserved definition");

        let audit = fixture.store.audit().expect("audits");

        assert_eq!(
            audit,
            StoreAudit {
                revisions: 3,
                rituals: 1,
                snapshots: 2,
                problems: Vec::new(),
            }
        );
        assert!(audit.is_clean());
        assert_eq!(audit.clone(), audit);
        assert!(format!("{audit:?}").contains("StoreAudit"));
    }

    #[test]
    fn an_audit_reports_a_definition_that_is_missing_or_no_longer_itself() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let child = fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records");
        fs::remove_file(fixture.file(&snapshot_relative(
            registration.root_revision.definition_text,
        )))
        .expect("removes one preserved definition");
        fs::write(
            fixture.file(&snapshot_relative(child.definition_text)),
            b"something else entirely",
        )
        .expect("corrupts the other");

        let audit = fixture.store.audit().expect("a broken store still audits");

        assert_eq!(audit.revisions, 2);
        assert_eq!(audit.snapshots, 0);
        assert!(!audit.is_clean());
        assert_eq!(
            audit
                .problems
                .iter()
                .map(|problem| problem.kind().clone())
                .collect::<Vec<_>>(),
            vec![
                LoreErrorKind::MissingSnapshotPayload,
                LoreErrorKind::SnapshotDigestMismatch,
            ]
        );
    }

    #[test]
    fn an_audit_reports_a_garbled_record_a_stray_entry_and_a_parent_that_is_gone() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records");
        let root = revision_relative(registration.root_revision.revision);
        fs::write(fixture.file(&root), b"nonsense").expect("garbles the root record");
        fs::write(
            fixture.file(&joined(REVISIONS_DIRECTORY, "notes.txt")),
            b"{}",
        )
        .expect("writes a stray revision entry");
        fs::write(fixture.file(&joined(RITUALS_DIRECTORY, "notes.txt")), b"{}")
            .expect("writes a stray registration entry");

        let audit = fixture.store.audit().expect("a broken store still audits");

        assert_eq!(audit.revisions, 1, "only the child still decodes");
        assert_eq!(audit.rituals, 1);
        let located: Vec<(String, LoreErrorKind)> = audit
            .problems
            .iter()
            .map(|problem| (problem.location().to_owned(), problem.kind().clone()))
            .collect();
        assert!(
            located.contains(&(
                joined(REVISIONS_DIRECTORY, "notes.txt"),
                LoreErrorKind::UnexpectedStoreEntry("notes.txt".to_owned())
            )),
            "problems were {located:?}"
        );
        assert!(
            located.contains(&(
                joined(RITUALS_DIRECTORY, "notes.txt"),
                LoreErrorKind::UnexpectedStoreEntry("notes.txt".to_owned())
            )),
            "problems were {located:?}"
        );
        assert_eq!(
            located
                .iter()
                .filter(|(location, _)| location == &root)
                .filter(|(_, kind)| matches!(kind, LoreErrorKind::MalformedRecordBytes(_)))
                .count(),
            2,
            "the garbled record is reported where it is walked and again as the child's parent"
        );
    }

    #[test]
    fn an_audit_reports_a_head_and_a_registration_that_no_longer_resolve() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let second = fixture.track(&path("second.toml"), &edited());
        fs::remove_file(fixture.file(&revision_relative(registration.ritual.head)))
            .expect("removes the record the head names");
        fs::write(
            fixture.file(&ritual_relative(second.ritual.lineage)),
            b"nonsense",
        )
        .expect("garbles the other registration");

        let audit = fixture.store.audit().expect("a broken store still audits");

        assert_eq!(audit.revisions, 1);
        assert_eq!(audit.rituals, 1);
        let kinds: Vec<LoreErrorKind> = audit
            .problems
            .iter()
            .map(|problem| problem.kind().clone())
            .collect();
        assert!(
            kinds.contains(&LoreErrorKind::MissingRevisionRecord(
                registration.ritual.head
            )),
            "problems were {kinds:?}"
        );
        assert!(
            kinds
                .iter()
                .any(|kind| matches!(kind, LoreErrorKind::MalformedRecordBytes(_))),
            "problems were {kinds:?}"
        );
    }

    #[test]
    fn an_audit_cannot_run_without_the_directories_it_walks() {
        let fixture = Fixture::new();
        fixture.track(&path("ci.toml"), BASE);

        fs::remove_dir_all(fixture.file(RITUALS_DIRECTORY)).expect("removes the registrations");
        assert_kind(
            &fixture
                .store
                .audit()
                .expect_err("there is no registrations directory to walk"),
            &LoreErrorKind::UnreadableStore(String::new()),
        );

        fs::remove_dir_all(fixture.file(REVISIONS_DIRECTORY)).expect("removes the revisions");
        assert_kind(
            &fixture
                .store
                .audit()
                .expect_err("there is no revisions directory to walk"),
            &LoreErrorKind::UnreadableStore(String::new()),
        );
    }

    #[test]
    fn an_audit_cannot_run_without_the_snapshots_directory() {
        let fixture = Fixture::new();
        fixture.track(&path("ci.toml"), BASE);

        fs::remove_dir_all(fixture.file(SNAPSHOTS_DIRECTORY)).expect("removes the snapshots");
        assert_kind(
            &fixture
                .store
                .audit()
                .expect_err("there is no snapshots directory to walk"),
            &LoreErrorKind::UnreadableStore(String::new()),
        );
    }

    #[test]
    fn a_revision_whose_embedded_identity_disagrees_with_its_storage_key_is_rejected() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let record = &registration.root_revision;

        // Write a second revision's record bytes under the first revision's
        // filename: the embedded revision identity disagrees with the key.
        let second = fixture
            .store
            .record_revision(
                &path("ci.toml"),
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records a child");
        let second_bytes = second.encode();
        let relative = revision_relative(record.revision);
        fs::write(fixture.file(&relative), &second_bytes).expect("swaps the record bytes");

        let error = fixture
            .store
            .revision(record.revision)
            .expect_err("the embedded revision does not match the storage key");
        assert_eq!(error.location(), relative);
        assert_eq!(
            error.kind(),
            &LoreErrorKind::StorageKeyMismatch {
                expected: record.revision.to_string(),
                found: second.revision.to_string(),
            }
        );
    }

    #[test]
    fn a_registration_whose_embedded_lineage_disagrees_with_its_storage_key_is_rejected() {
        let fixture = Fixture::new();
        let first = fixture.track(&path("ci.toml"), BASE);
        let second = fixture.track(&path("second.toml"), &edited());

        // Write the second registration's bytes under the first's filename.
        let second_bytes = second.ritual.encode();
        let relative = ritual_relative(first.ritual.lineage);
        fs::write(fixture.file(&relative), &second_bytes).expect("swaps the registration bytes");

        let error = fixture
            .store
            .registered_rituals()
            .expect_err("the embedded lineage does not match the storage key");
        assert_eq!(error.location(), relative);
        assert_eq!(
            error.kind(),
            &LoreErrorKind::StorageKeyMismatch {
                expected: first.ritual.lineage.to_string(),
                found: second.ritual.lineage.to_string(),
            }
        );
    }

    #[test]
    fn audit_detects_forged_identity_claims_through_the_shared_semantic_validator() {
        let fixture = Fixture::new();
        let genuine = fixture.track(&path("ci.toml"), giwri_definition::WORKED_EXAMPLE);
        let unrelated = Fixture::new().track(&path("ci.toml"), BASE).root_revision;

        // Forge the normalized_definition field in the stored record.
        let forged = DefinitionRevisionRecord {
            normalized_definition: unrelated.normalized_definition,
            ..genuine.root_revision.clone()
        };
        let relative = revision_relative(genuine.root_revision.revision);
        fs::write(fixture.file(&relative), forged.encode()).expect("writes the forged record");

        let audit = fixture.store.audit().expect("audits");

        assert!(
            !audit.is_clean(),
            "the shared semantic validator detects the forged identity"
        );
        assert!(
            audit.problems.iter().any(|problem| matches!(
                problem.kind(),
                LoreErrorKind::RecordedIdentityMismatch(member) if member == "normalized_definition"
            )),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn audit_detects_forged_fault_overlay_through_the_shared_semantic_validator() {
        let fixture = Fixture::new();
        let genuine = fixture.track(&path("ci.toml"), giwri_definition::WORKED_EXAMPLE);

        // The worked example has a fault overlay; forge it to None.
        let forged = DefinitionRevisionRecord {
            normalized_fault_overlay: None,
            ..genuine.root_revision.clone()
        };
        let relative = revision_relative(genuine.root_revision.revision);
        fs::write(fixture.file(&relative), forged.encode()).expect("writes the forged record");

        let audit = fixture.store.audit().expect("audits");

        assert!(!audit.is_clean());
        assert!(
            audit.problems.iter().any(|problem| matches!(
                problem.kind(),
                LoreErrorKind::RecordedIdentityMismatch(member) if member == "normalized_fault_overlay"
            )),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn audit_detects_forged_run_metadata_through_the_shared_semantic_validator() {
        let fixture = Fixture::new();
        let genuine = fixture.track(&path("ci.toml"), giwri_definition::WORKED_EXAMPLE);

        // The worked example has run metadata; forge it to None.
        let forged = DefinitionRevisionRecord {
            normalized_run_metadata: None,
            ..genuine.root_revision.clone()
        };
        let relative = revision_relative(genuine.root_revision.revision);
        fs::write(fixture.file(&relative), forged.encode()).expect("writes the forged record");

        let audit = fixture.store.audit().expect("audits");

        assert!(!audit.is_clean());
        assert!(
            audit.problems.iter().any(|problem| matches!(
                problem.kind(),
                LoreErrorKind::RecordedIdentityMismatch(member) if member == "normalized_run_metadata"
            )),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn audit_detects_false_schema_version_through_the_shared_semantic_validator() {
        let fixture = Fixture::new();
        let genuine = fixture.track(&path("ci.toml"), giwri_definition::WORKED_EXAMPLE);

        let forged = DefinitionRevisionRecord {
            definition_schema_version: "9.9.9".to_owned(),
            ..genuine.root_revision.clone()
        };
        let relative = revision_relative(genuine.root_revision.revision);
        fs::write(fixture.file(&relative), forged.encode()).expect("writes the forged record");

        let audit = fixture.store.audit().expect("audits");

        assert!(!audit.is_clean());
        assert!(
            audit.problems.iter().any(|problem| matches!(
                problem.kind(),
                LoreErrorKind::RecordedIdentityMismatch(member) if member == "definition_schema_version"
            )),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn audit_detects_a_revision_parent_cycle() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let child = fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records");

        // Create a cycle: make the root's record claim the child as its parent.
        let cyclic_root = DefinitionRevisionRecord {
            parents: vec![child.revision],
            ..registration.root_revision.clone()
        };
        let relative = revision_relative(registration.root_revision.revision);
        fs::write(fixture.file(&relative), cyclic_root.encode()).expect("writes the cyclic record");

        let audit = fixture.store.audit().expect("audits");

        assert!(!audit.is_clean(), "a parent cycle must be reported");
        assert!(
            audit
                .problems
                .iter()
                .any(|problem| matches!(problem.kind(), LoreErrorKind::RevisionParentCycle(_))),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn a_valid_unreferenced_snapshot_is_accepted_as_preservation_residue() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);

        // Write a new valid snapshot that no revision references.
        let orphan_text = &edited();
        let orphan_digest = ContentDigest::compute(
            giwri_core::DigestDomain::DefinitionText,
            orphan_text.as_bytes(),
        );
        let orphan_relative = snapshot_relative(orphan_digest);
        fs::write(fixture.file(&orphan_relative), orphan_text.as_bytes())
            .expect("writes an orphan snapshot");

        let audit = fixture.store.audit().expect("audits");

        assert!(
            audit.is_clean(),
            "an unreferenced snapshot whose content verifies is residue, not corruption: {:?}",
            audit.problems
        );
        assert_eq!(
            audit.snapshots, 2,
            "the referenced snapshot and the orphan are both counted"
        );
        let _ = registration;
    }

    #[test]
    fn a_corrupt_unreferenced_snapshot_is_detected_during_exhaustive_verification() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        fixture.track(&tracked, BASE);

        // Write a corrupt snapshot that no revision references.
        let orphan_digest = ContentDigest::compute(
            giwri_core::DigestDomain::DefinitionText,
            edited().as_bytes(),
        );
        let orphan_relative = snapshot_relative(orphan_digest);
        fs::write(fixture.file(&orphan_relative), b"corrupted content")
            .expect("writes a corrupt orphan snapshot");

        let audit = fixture.store.audit().expect("audits");

        assert!(
            !audit.is_clean(),
            "a corrupt unreferenced snapshot must be reported"
        );
        assert!(
            audit
                .problems
                .iter()
                .any(|problem| matches!(problem.kind(), LoreErrorKind::SnapshotDigestMismatch)),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn a_valid_sibling_revision_shape_is_never_reported_as_corruption() {
        let fixture = Fixture::new();
        let tracked = path("ci.toml");
        let registration = fixture.track(&tracked, BASE);
        let winner = fixture
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("the first author records");
        let sibling = fixture
            .store
            .record_revision(
                &tracked,
                &commented(),
                winner.revision,
                IdenticalContentPolicy::Refuse,
            )
            .expect("a sibling from the same parent");

        let audit = fixture.store.audit().expect("audits");

        assert!(
            audit.is_clean(),
            "siblings are a valid graph shape: {:?}",
            audit.problems
        );
        assert_eq!(audit.revisions, 3);
        let _ = sibling;
    }

    #[test]
    fn a_valid_multiple_parent_revision_shape_is_accepted_by_audit() {
        // The schema permits multiple parents (a merge). We construct one
        // by absorbing a record that names two known parents.
        let source = Fixture::new();
        let tracked = path("ci.toml");
        let registration = source.track(&tracked, BASE);
        let branch = source
            .store
            .record_revision(
                &tracked,
                &edited(),
                registration.ritual.head,
                IdenticalContentPolicy::Refuse,
            )
            .expect("records a branch");

        // Build a merge record naming two parents.
        let identity = DocumentIdentity::compute(&commented())
            .expect("computes identity")
            .0;
        let merge = DefinitionRevisionRecord {
            revision: DefinitionRevisionId::generate(),
            lineage: registration.ritual.lineage,
            parents: vec![registration.root_revision.revision, branch.revision],
            binding: BindingStatus::Bound,
            origin: RevisionOrigin::Authored,
            definition_text: identity.definition_text(),
            normalized_definition: identity.normalized_definition(),
            normalized_fault_overlay: identity.normalized_fault_overlay(),
            normalized_run_metadata: identity.normalized_run_metadata(),
            definition_schema_version: giwri_definition::SCHEMA_VERSION.to_owned(),
            provenance_note: None,
        };
        source
            .store
            .absorb_revision(&merge, &commented())
            .expect("absorbs the merge record");

        let audit = source.store.audit().expect("audits");

        assert!(
            audit.is_clean(),
            "a multiple-parent merge is a valid graph shape: {:?}",
            audit.problems
        );
        assert_eq!(audit.revisions, 3);
    }

    #[test]
    fn detect_cycle_returns_none_for_acyclic_graphs() {
        let a = DefinitionRevisionId::generate();
        let b = DefinitionRevisionId::generate();
        let c = DefinitionRevisionId::generate();
        // a -> b -> c (acyclic chain)
        assert!(detect_cycle(&[a, b, c], &[(a, b), (b, c)]).is_none());
        // empty graph
        assert!(detect_cycle(&[], &[]).is_none());
        // single node, no edges
        assert!(detect_cycle(&[a], &[]).is_none());
    }

    #[test]
    fn detect_cycle_finds_self_loop_and_longer_cycles() {
        let a = DefinitionRevisionId::generate();
        let b = DefinitionRevisionId::generate();
        let c = DefinitionRevisionId::generate();

        // Self-loop: a -> a
        assert!(detect_cycle(&[a], &[(a, a)]).is_some());

        // Two-node cycle: a -> b -> a
        assert!(detect_cycle(&[a, b], &[(a, b), (b, a)]).is_some());

        // Three-node cycle: a -> b -> c -> a
        assert!(detect_cycle(&[a, b, c], &[(a, b), (b, c), (c, a)]).is_some());
    }

    #[test]
    fn detect_cycle_ignores_edges_to_absent_nodes() {
        let a = DefinitionRevisionId::generate();
        let absent = DefinitionRevisionId::generate();
        // a -> absent, but absent is not in the revision_ids: no cycle.
        assert!(detect_cycle(&[a], &[(a, absent)]).is_none());
    }

    #[test]
    fn snapshot_digest_of_entry_parses_valid_hex_and_rejects_nonsense() {
        let digest =
            ContentDigest::compute(giwri_core::DigestDomain::DefinitionText, b"some bytes");
        let hex = digest_hex(digest);

        let parsed = snapshot_digest_of_entry(&hex).expect("parses a valid hex entry");
        assert_eq!(parsed, digest);

        let error =
            snapshot_digest_of_entry("not-hex-at-all").expect_err("nonsense is not a digest");
        assert_eq!(
            error.kind(),
            &LoreErrorKind::UnexpectedStoreEntry("not-hex-at-all".to_owned())
        );
    }

    #[test]
    fn audit_collects_storage_key_mismatch_as_a_problem_rather_than_aborting() {
        let fixture = Fixture::new();
        let first = fixture.track(&path("ci.toml"), BASE);
        let second = fixture.track(&path("second.toml"), &edited());

        // Swap the registration bytes so the embedded lineage disagrees.
        let relative = ritual_relative(first.ritual.lineage);
        fs::write(fixture.file(&relative), second.ritual.encode())
            .expect("swaps registration bytes");

        let audit = fixture.store.audit().expect("a broken store still audits");

        assert!(!audit.is_clean());
        assert!(
            audit
                .problems
                .iter()
                .any(|problem| matches!(problem.kind(), LoreErrorKind::StorageKeyMismatch { .. })),
            "problems were {:?}",
            audit.problems
        );
        // The audit continued past the first problem.
        assert!(
            audit.rituals >= 1,
            "the audit counted valid registrations despite the broken one"
        );
    }

    #[test]
    fn audit_reports_a_stray_file_in_the_snapshot_namespace() {
        let fixture = Fixture::new();
        fixture.track(&path("ci.toml"), BASE);

        // Place a file in the snapshots directory whose name is not valid hex.
        let stray = joined(SNAPSHOTS_DIRECTORY, "not-a-hex-digest");
        fs::write(fixture.file(&stray), b"stray content").expect("writes a stray snapshot file");

        let audit = fixture.store.audit().expect("audits");

        assert!(!audit.is_clean());
        assert!(
            audit.problems.iter().any(|problem| matches!(
                problem.kind(),
                LoreErrorKind::UnexpectedStoreEntry(name) if name == "not-a-hex-digest"
            )),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn audit_reports_a_snapshot_whose_bytes_are_not_valid_utf8() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), giwri_definition::WORKED_EXAMPLE);

        // Replace the preserved snapshot with non-UTF-8 bytes that hash to the
        // same digest. Since we cannot construct such bytes, we instead place
        // non-UTF-8 bytes directly; the content-addressed reader will report a
        // digest mismatch before the semantic validator even runs.
        let relative = snapshot_relative(registration.root_revision.definition_text);
        fs::write(fixture.file(&relative), [0xFF, 0xFE, 0xFD]).expect("writes invalid UTF-8");

        let audit = fixture.store.audit().expect("audits");

        assert!(!audit.is_clean());
        assert!(
            audit
                .problems
                .iter()
                .any(|problem| matches!(problem.kind(), LoreErrorKind::SnapshotDigestMismatch)),
            "problems were {:?}",
            audit.problems
        );
    }

    #[test]
    fn verify_recorded_identity_rejects_non_utf8_bytes() {
        let record = Fixture::new().track(&path("ci.toml"), BASE).root_revision;

        let error = verify_recorded_identity(&record, &[0xFF, 0xFE, 0xFD])
            .expect_err("non-UTF-8 bytes cannot have an identity");
        assert_eq!(error.location(), revision_relative(record.revision));
        assert_kind(
            &error,
            &LoreErrorKind::UnidentifiableDocument(unidentifiable_document()),
        );
    }

    #[test]
    fn detect_cycle_handles_convergent_parents_without_false_positive() {
        // a has parents [b, c] and c has parent [b]: an acyclic graph where
        // b is reachable from a through two paths. DFS pushes b twice while
        // it is white; the first pop processes and finishes it (black), and
        // the second pop finds it black and skips it — no cycle.
        let a = DefinitionRevisionId::generate();
        let b = DefinitionRevisionId::generate();
        let c = DefinitionRevisionId::generate();
        assert!(detect_cycle(&[a, b, c], &[(a, b), (a, c), (c, b)]).is_none());
    }

    #[test]
    fn the_public_surface_compares_clones_and_renders() {
        let fixture = Fixture::new();
        let registration = fixture.track(&path("ci.toml"), BASE);
        let plan = ImportPlan::PreserveApocryphal;
        let outcome = ImportOutcome::OriginRecovered(Box::new(registration.root_revision.clone()));

        assert_eq!(plan.clone(), plan);
        assert_ne!(
            plan,
            ImportPlan::EstablishNewRoot {
                tracked_path: path("ci.toml"),
                name: name("ci"),
            }
        );
        assert!(format!("{plan:?}").contains("PreserveApocryphal"));
        assert_eq!(outcome.clone(), outcome);
        assert!(format!("{outcome:?}").contains("OriginRecovered"));
        assert_eq!(registration.clone(), registration);
        assert!(format!("{registration:?}").contains("RitualRegistration"));
        assert_eq!(
            IdenticalContentPolicy::Refuse,
            IdenticalContentPolicy::Refuse.clone()
        );
        assert_ne!(
            IdenticalContentPolicy::Refuse,
            IdenticalContentPolicy::Record
        );
        assert!(format!("{:?}", IdenticalContentPolicy::Record).contains("Record"));
    }
}
