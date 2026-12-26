//! The Ritual-history domain facade over the one persistence architecture.
//!
//! Everything durable here is an ordinary history-authority record: a canonical
//! body preserved into the logical CAS, named by a `RecordId` the
//! `RecordRegistry` admits. There is no second byte store, no second record
//! encoding, and no directory of JSON files this crate writes.
//!
//! ```text
//! `LoreStore`              Ritual-facing operations: track, status, record,
//!                        snapshot, import, verify
//!        |
//!        v
//! giwri-history          Grimoire, `RitualRevision`, `TetherResolution`,
//!                        Bloodline, `BloodlineAdvance`, `GrimoireDerivation`
//!        |
//!        v
//! `RecordRegistry`         `RecordId` -> ContentDigest, transactionally
//!        |
//!        v
//! `ContentStore`           all immutable content, including record bodies and
//!                        the exact authored definition bytes
//! ```
//!
//! # What replaced the store-wide mutation lock
//!
//! The M1 store moved one mutable head by compare-and-set, and a compare-and-set
//! is only a compare-and-set if nothing lands between the compare and the set —
//! so every mutating operation took one advisory lock on `lore/mutation.lock`
//! and held it across the whole sequence.
//!
//! There is no mutable head any more, so there is nothing to serialize. Scion is
//! *derived* from immutable `BloodlineAdvance` observations, each recording the
//! exact frontier it observed. Two authors advancing from one frontier no longer
//! race: both observations are true, both are kept, and the Bloodline is
//! reported as having rival Scion claimants until its succession is explicitly
//! settled. Atomicity where it is genuinely required — a Grimoire and its
//! initial Root — is a registry transaction, not a lock. Last-writer-wins was
//! the thing the lock existed to prevent, and the model no longer has a writer
//! that could win.
//!
//! # Truthful partial completion
//!
//! Only one multi-record group is atomic: a Grimoire and its affirmative Root,
//! so ordinary creation can never finalize a rootless Grimoire. Everything else
//! composes as porcelain, and a partially completed composition is a valid
//! history rather than corruption. `track` therefore reports the Grimoire it
//! established even when establishing the maintained continuation afterwards
//! failed, and `record` reports the `RitualRevision` it recorded even when the
//! Bloodline advancement was refused — because refusing to select something has
//! never made the authoring observation false.

use crate::divergence::{BoundRitual, Divergence, RitualStatus};
use crate::lore_error::{LoreError, LoreErrorKind, LoreResult};
use giwri_domain::{AuthorityContext, ContentDigest, DigestDomain, EnginePrivateRoot, RecordId};
use giwri_grammar::{Name, RitualBinding, SchemaVersion};
use giwri_history::{
    Ancestry, Bloodline, BloodlineAdvance, BloodlineAdvanceId, BloodlineId, Grimoire, GrimoireId,
    HistoryClosure, HistoryError, HistoryErrorKind, HistoryIdentity, HistoryName, HistoryRecord,
    NormalizedDomains, ObservedFrontier, ParentSet, RitualRevision, RitualRevisionId, Selection,
    SourceEvidence, advance_frontier, establish_grimoire, load_history, record_observation, scion,
    verify_history,
};
use giwri_ritual::{DocumentIdentity, NORMALIZATION_SCHEMA};
use giwri_store::{
    CONTENT_INDEX_LOCATION, ContentIndex, ContentStore, DurabilityObservation, DurableContentIndex,
    DurableRecordRegistry, LocalObjectStore, RegistrySnapshot, StoreError, StoreErrorKind,
    recover_local_content_index, verify_local_content_index,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The name `track` gives the maintained continuation it establishes.
///
/// One spelling, so a project that never chose a Bloodline name still has a
/// predictable one to bind to. Choosing another is a Bloodline-vocabulary CLI
/// question that remains deliberately unfrozen.
pub const DEFAULT_BLOODLINE_NAME: &str = "stable";

/// Where an import's bytes came from, preserved as opaque descriptive text
/// because an origin GIWRI parsed would be a claim about history it never
/// observed.
const APOCRYPHAL_ORIGIN: &str = "apocryphal import: origin not locally verifiable";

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

/// Whether an author has knowingly accepted creating a rival Scion claimant.
///
/// A stale observed frontier does not make the newly authored revision false,
/// and proceeding from one is a legitimate choice — but it is never made
/// automatically. Machine-readable operation surfaces the choice and refuses to
/// take it on the author's behalf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RivalPolicy {
    /// Refuse the advancement and report the divergence. The revision stands.
    Refuse,
    /// Proceed from the stale frontier, knowingly creating a rival claimant.
    Accept,
}

/// What an import should do with a definition of incomplete provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportPlan {
    /// Preserve the exact revision as the Root of a fresh Grimoire with no
    /// maintained continuation: valid, possibly executable, of uncertain
    /// origin, and continued by nothing.
    PreserveApocryphal,
    /// Establish the definition as the Root of a fresh Grimoire and maintain a
    /// continuation through it under this label.
    EstablishNewRoot { name: Name },
}

/// The maintained continuation a registration established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Continuation {
    pub bloodline: BloodlineId,
    pub advance: BloodlineAdvanceId,
}

/// A newly established Grimoire, its Root revision, and the continuation
/// through it where one was established.
///
/// The Grimoire and the Root finalize together. The continuation is a separate
/// pair of finalizations afterwards, so [`Self::incomplete`] carries the
/// refusal when a truthfully partial registration is what actually happened.
#[derive(Debug, Clone, PartialEq)]
pub struct RitualRegistration {
    pub grimoire: GrimoireId,
    pub root_revision: Box<RitualRevision>,
    pub continuation: Option<Continuation>,
    /// Why no continuation was established, when the caller asked for one and
    /// it did not finalize.
    pub incomplete: Option<LoreError>,
}

impl RitualRegistration {
    /// Whether everything the operation set out to establish finalized.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.incomplete.is_none()
    }
}

/// What an import did.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportOutcome {
    /// The exact authored bytes already occur in these revision observations.
    /// Nothing was recorded, because this plan asked only that the content be
    /// preserved. The matches establish correspondence, never origin.
    ContentMatched(Vec<RitualRevisionId>),
    /// A fresh Grimoire was established with a maintained continuation.
    RootEstablished(Box<RitualRegistration>),
    /// A fresh Grimoire was established with no maintained continuation: the
    /// revision is preserved forever and continued by nothing.
    ApocryphalPreserved(Box<RitualRegistration>),
}

impl ImportOutcome {
    /// What the import established, absent when it recorded nothing because the
    /// bytes already occur in local history.
    #[must_use]
    pub fn registration(&self) -> Option<&RitualRegistration> {
        match self {
            Self::RootEstablished(registration) | Self::ApocryphalPreserved(registration) => {
                Some(registration)
            }
            Self::ContentMatched(_) => None,
        }
    }

    /// The revision observations carrying exactly these bytes, empty unless
    /// that is what the import found. Correspondence only, never origin.
    #[must_use]
    pub fn content_matches(&self) -> &[RitualRevisionId] {
        match self {
            Self::ContentMatched(matches) => matches,
            Self::RootEstablished(_) | Self::ApocryphalPreserved(_) => &[],
        }
    }
}

/// What the Bloodline half of a composed `record` did.
#[derive(Debug, Clone, PartialEq)]
pub enum AdvanceOutcome {
    /// The Bloodline advanced onto the newly recorded revision.
    Advanced(BloodlineAdvanceId),
    /// The author knowingly proceeded from a stale observed frontier, so this
    /// Bloodline now has rival Scion claimants.
    RivalCreated(BloodlineAdvanceId),
    /// Advancement was refused. The recorded revision remains truthful history.
    Refused(Box<LoreError>),
}

impl AdvanceOutcome {
    /// The selection observation this recorded, absent when it was refused.
    #[must_use]
    pub const fn advance(&self) -> Option<BloodlineAdvanceId> {
        match self {
            Self::Advanced(id) | Self::RivalCreated(id) => Some(*id),
            Self::Refused(_) => None,
        }
    }

    /// Why the advancement was refused, absent when it was not.
    #[must_use]
    pub fn refusal(&self) -> Option<&LoreError> {
        match self {
            Self::Refused(error) => Some(error),
            Self::Advanced(_) | Self::RivalCreated(_) => None,
        }
    }

    /// Whether this selection knowingly created a rival Scion claimant.
    #[must_use]
    pub const fn created_a_rival(&self) -> bool {
        matches!(self, Self::RivalCreated(_))
    }
}

/// A recorded `RitualRevision` and, separately, what became of the selection.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordOutcome {
    pub revision: Box<RitualRevision>,
    pub advance: AdvanceOutcome,
}

impl RecordOutcome {
    /// Whether the composed operation completed both halves.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        !matches!(self.advance, AdvanceOutcome::Refused(_))
    }
}

/// What an exhaustive walk of a reopened history found.
///
/// The counts and problems compose the substrate's own walk, the history
/// domain's walk, and the one derived-identity check this crate owns. Nothing
/// here re-implements any of the three.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreAudit {
    /// Registry admissions whose bodies were present and verified.
    pub admissions: usize,
    /// History record bodies decoded through the one decoder.
    pub records: usize,
    /// `RitualRevision` records whose preserved definition was present and whose derived
    /// identity claims recompute from it.
    pub revisions: usize,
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

/// The Ritual history of one project, over that project's durable substrate.
pub struct LoreStore {
    content: Arc<ContentStore<LocalObjectStore>>,
    registry: DurableRecordRegistry,
    history: HistoryClosure,
}

/// What one composed [`LoreStore::record`] was asked to do beyond preserving
/// the revision itself.
///
/// Recording the revision is unconditional; these three are the *selection*
/// decisions, and they are gathered here because they belong to the same
/// question — what should happen to the maintained continuation — rather than
/// being three unrelated flags on one long call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordIntent {
    /// The Scion the author observed, when they observed one. Absent means
    /// "whatever this replica currently resolves to".
    pub expected: Option<RitualRevisionId>,
    /// Whether byte-identical content is an authoring event or a mistake.
    pub identical: IdenticalContentPolicy,
    /// Whether the author has accepted creating a rival Scion claimant.
    pub rivals: RivalPolicy,
}

impl RecordIntent {
    /// The ordinary editing path: continue whatever is selected, refuse a
    /// no-op, and never create a rival without being asked.
    #[must_use]
    pub const fn ordinary() -> Self {
        Self {
            expected: None,
            identical: IdenticalContentPolicy::Refuse,
            rivals: RivalPolicy::Refuse,
        }
    }
}

impl std::fmt::Debug for LoreStore {
    /// The substrate handles are deliberately not shown: they are backend
    /// mechanism, and the only thing a reader of this wants is how much history
    /// is loaded.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoreStore")
            .field("records", &self.history.len())
            .finish_non_exhaustive()
    }
}

impl LoreStore {
    /// Creates the durable substrate beneath a project root, or adopts the one
    /// already there, and loads every history record it has admitted.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that prevented the substrate from opening,
    /// or the first history record that would make the loaded history false.
    pub fn initialize(project_root: &Path) -> LoreResult<Self> {
        Self::observed_by(project_root, DurabilityObservation::unobserved())
    }

    /// Creates or adopts the substrate with `observation` watching every
    /// durability boundary beneath it.
    ///
    /// This is how a caller establishes what a composed operation leaves behind
    /// when it is interrupted partway. `track` and `record` are porcelain over
    /// several finalizations, and "the revision is recorded but nothing selected
    /// it" is a state the model says is valid — an observation that stops the
    /// second transaction is the only way to reach it deliberately rather than
    /// waiting for a real crash.
    ///
    /// # Errors
    ///
    /// As [`Self::initialize`].
    pub fn observed_by(
        project_root: &Path,
        observation: DurabilityObservation,
    ) -> LoreResult<Self> {
        // The rebuildable content index shares the metadata file's one
        // exclusive handle with the authoritative registry, so the index role
        // opens first and the registry derives from it. Attaching it to the
        // content store keeps it learning each Preserve; recovering it here is
        // the reopening half of the same law — an index an interruption left
        // behind is rebuilt from the enumerable layout, while one that
        // contradicts the layout is left for [`Self::verify`] to report.
        let index = Arc::new(DurableContentIndex::create(project_root)?);
        let content = Arc::new(
            ContentStore::observed_by(
                LocalObjectStore::observed_by(project_root, observation.clone())?,
                observation.clone(),
            )
            .with_index(Arc::clone(&index) as Arc<dyn ContentIndex>),
        );
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            observation,
            index.as_ref(),
        );
        recover_local_content_index(content.as_ref(), index.as_ref())?;
        let history = load_history(content.as_ref(), &registry)?;
        Ok(Self {
            content,
            registry,
            history,
        })
    }

    /// Opens the substrate beneath a project root that already has one.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::StoreNotInitialized`] when no substrate has been
    /// created there, and otherwise as [`Self::initialize`].
    pub fn open(project_root: &Path) -> LoreResult<Self> {
        if registry_file(project_root).is_file() {
            Self::initialize(project_root)
        } else {
            Err(LoreError::new(
                engine_root(project_root).display().to_string(),
                LoreErrorKind::StoreNotInitialized,
            ))
        }
    }

    /// Reads and validates the existing history without opening the registry
    /// file, and without creating, repairing or changing any store or index
    /// state.
    ///
    /// This is the read path for explanation commands, so it answers while
    /// another invocation is writing the project: the admissions come from a
    /// [`RegistrySnapshot`] copied between two of that writer's writes, which
    /// holds every finalized group whole or not at all. An absent registry is
    /// a truthful `StoreNotInitialized` result, and an admitted record whose
    /// CAS body is absent remains an integrity failure rather than being
    /// repaired or replaced by an empty history.
    ///
    /// The result is the history alone rather than a store: a store over a
    /// copy of the registry could accept an admission and lose it.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::StoreNotInitialized`] when no registry exists,
    /// and otherwise any object-store, registry, record-decoding, or history
    /// closure rejection. No write or index recovery occurs.
    pub fn read_history(project_root: &Path) -> LoreResult<HistoryClosure> {
        if !registry_file(project_root).exists() {
            return Err(LoreError::new(
                project_root.display().to_string(),
                LoreErrorKind::StoreNotInitialized,
            ));
        }
        let objects = LocalObjectStore::open_existing(project_root)?.ok_or_else(|| {
            LoreError::from(StoreError::new(
                "store/objects",
                StoreErrorKind::UnreadableObjectStore(
                    "the existing history registry has no local object store".to_owned(),
                ),
            ))
        })?;
        let admissions = RegistrySnapshot::read(project_root)?;
        Ok(load_history(&ContentStore::new(objects), &admissions)?)
    }

    /// Everything this project's history holds.
    #[must_use]
    pub const fn history(&self) -> &HistoryClosure {
        &self.history
    }

    /// The logical CAS every preserved definition and record body lives in.
    #[must_use]
    pub fn content(&self) -> &ContentStore<LocalObjectStore> {
        self.content.as_ref()
    }

    /// Whether this history already holds exactly this record.
    ///
    /// A record it holds with a *different* body is not "held": that is an
    /// integrity failure, and admitting it is what reports it.
    #[must_use]
    pub fn holds(&self, record: &HistoryRecord) -> bool {
        self.history.converges(record).unwrap_or(false)
    }

    /// Records one already-built history observation.
    ///
    /// This is the seam that admits a record built outside the ordinary
    /// authoring operations (`track`, `record`, `import`), so a probe can
    /// construct an adversarial or forged record and exercise the same
    /// validation an authored one meets, rather than a parallel check written
    /// only for tests.
    ///
    /// # Errors
    ///
    /// Returns the domain rejection when the record would contradict this
    /// history, or the storage failure that stopped it becoming durable.
    pub fn admit(&mut self, record: &HistoryRecord) -> LoreResult<()> {
        record_observation(
            self.content.as_ref(),
            &self.registry,
            &mut self.history,
            record,
        )?;
        Ok(())
    }

    /// Establishes a Grimoire, its Root revision, and a maintained continuation
    /// through it.
    ///
    /// The Grimoire and its Root finalize in one registry transaction. The
    /// Bloodline and its first selection are separate finalizations afterwards,
    /// because recording history and maintaining a continuation through it are
    /// separate authorities. A registration whose continuation did not finalize
    /// is truthful partial completion, not corruption.
    ///
    /// # Errors
    ///
    /// Returns the identity rejection when `text` is not a Ritual root document,
    /// or the storage or history failure that stopped the atomic pair.
    pub fn track(
        &mut self,
        authority: &AuthorityContext,
        label: &Name,
        location: &str,
        text: &str,
    ) -> LoreResult<RitualRegistration> {
        let identity = identity_of(location, text)?;
        self.establish(authority, Some(label), &identity, text, None)
    }

    /// Reports what this history knows about one working definition.
    ///
    /// # Errors
    ///
    /// Returns the identity rejection when `text` is not a Ritual root document
    /// — an unparseable file has no identity to compare — the binding rejection
    /// when the alias names identities this history does not hold, and any
    /// storage failure.
    pub fn status(
        &self,
        binding: Option<(&str, &RitualBinding)>,
        location: &str,
        text: &str,
    ) -> LoreResult<RitualStatus> {
        let identity = identity_of(location, text)?;
        let Some((alias, binding)) = binding else {
            return Ok(RitualStatus::Untracked {
                content_matches: self.revisions_with_exact_content(identity.definition_text()),
                definition_text: identity.definition_text(),
            });
        };
        let bound = self.resolve(alias, binding)?;
        match scion(&self.history, bound.bloodline) {
            Selection::Unselected => Ok(RitualStatus::Unselected {
                bound,
                definition_text: identity.definition_text(),
            }),
            Selection::Rival(claimants) => Ok(RitualStatus::RivalScions { bound, claimants }),
            Selection::Scion(revision) => {
                let scion = self.require_revision(revision)?;
                let divergence = Divergence::between(&scion, &identity);
                Ok(RitualStatus::Tracked {
                    bound,
                    scion: Box::new(scion),
                    divergence,
                })
            }
        }
    }

    /// Records one `RitualRevision` and, as a separate finalization, advances the
    /// Bloodline onto it.
    ///
    /// `expected` is the Scion the author observed. It is not a compare-and-set:
    /// a stale expectation does not make the new revision false, so the revision
    /// is recorded either way and only the *selection* is governed by the
    /// stale-frontier rules. Proceeding from a stale frontier creates a rival
    /// Scion claimant and is never done on the author's behalf.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::BloodlineUnselected`] when the Bloodline has
    /// nominated nothing to build on, [`HistoryErrorKind::DivergentBloodline`]
    /// when its succession must be reconciled first,
    /// [`LoreErrorKind::ExpectedScionMismatch`] when `expected` names a revision
    /// this Bloodline never selected, [`LoreErrorKind::IdenticalContent`] under
    /// [`IdenticalContentPolicy::Refuse`], and any storage or history failure
    /// that stopped the revision from being recorded.
    pub fn record(
        &mut self,
        authority: &AuthorityContext,
        bound: &BoundRitual,
        location: &str,
        text: &str,
        intent: &RecordIntent,
    ) -> LoreResult<RecordOutcome> {
        let identity = identity_of(location, text)?;
        let (base, observed) = self.observed_selection(bound, intent.expected)?;
        let parent = self.require_revision(base)?;
        if parent.document_snapshot() == identity.definition_text()
            && intent.identical == IdenticalContentPolicy::Refuse
        {
            return Err(LoreError::new(location, LoreErrorKind::IdenticalContent));
        }

        let ancestry = Ancestry::Parents(ParentSet::assert(location, vec![base])?);
        let revision =
            self.record_revision(authority, bound.grimoire, ancestry, &identity, text)?;
        let advance = self.advance_onto(authority, bound, &revision, observed, intent.rivals);
        Ok(RecordOutcome {
            revision: Box::new(revision),
            advance,
        })
    }

    /// Preserves the exact working definition as a `RitualRevision` whose
    /// placement in its Grimoire's ancestry is unresolved.
    ///
    /// The revision belongs to the Grimoire and its bytes are preserved
    /// exactly; what is missing is the historical interpretation of where it
    /// attaches. That is a fact about ancestry alone: no Bloodline moves, and
    /// an untethered revision cannot be selected until an additive
    /// `TetherResolution` places it.
    ///
    /// # Errors
    ///
    /// Returns the identity rejection when `text` is not a Ritual root document,
    /// and any storage or history failure.
    pub fn snapshot_unresolved(
        &mut self,
        authority: &AuthorityContext,
        grimoire: GrimoireId,
        location: &str,
        text: &str,
    ) -> LoreResult<RitualRevision> {
        let identity = identity_of(location, text)?;
        self.record_revision(authority, grimoire, Ancestry::Unresolved, &identity, text)
    }

    /// Takes in a definition that arrived without locally verifiable history.
    ///
    /// Exact content identity may show the bytes already occur in local history.
    /// Such equality is correspondence only; it never supplies an origin. Where
    /// no trustworthy prior Grimoire identity exists, an import establishes a
    /// fresh Grimoire root — which is what "the origin is not known" honestly
    /// looks like in a model where every revision belongs to exactly one
    /// Grimoire.
    ///
    /// # Errors
    ///
    /// Returns the identity rejection when `text` is not a Ritual root document,
    /// and any storage or history failure.
    pub fn import(
        &mut self,
        authority: &AuthorityContext,
        location: &str,
        text: &str,
        plan: &ImportPlan,
    ) -> LoreResult<ImportOutcome> {
        let identity = identity_of(location, text)?;
        let source = SourceEvidence::new(HistoryName::new(location, APOCRYPHAL_ORIGIN)?);
        match plan {
            ImportPlan::PreserveApocryphal => {
                let matches = self.revisions_with_exact_content(identity.definition_text());
                if matches.is_empty() {
                    self.establish(authority, None, &identity, text, Some(source))
                        .map(|registration| {
                            ImportOutcome::ApocryphalPreserved(Box::new(registration))
                        })
                } else {
                    Ok(ImportOutcome::ContentMatched(matches))
                }
            }
            ImportPlan::EstablishNewRoot { name } => self
                .establish(authority, Some(name), &identity, text, Some(source))
                .map(|registration| ImportOutcome::RootEstablished(Box::new(registration))),
        }
    }

    /// Walks everything this project holds and reports what is wrong with it.
    ///
    /// The walk composes three verifiers and re-implements none of them:
    /// [`giwri_store::verify`] establishes that every admission's body is
    /// present and verifies under the identity that named it,
    /// [`giwri_history::verify_history`] decodes each body through the one
    /// decoder and assembles them through the one validator, and this crate adds
    /// the one check neither can make — that each `RitualRevision`'s *derived*
    /// identity claims still recompute from the definition it names. A record
    /// whose claims do not hold would otherwise go on answering every later
    /// divergence comparison with a lie.
    #[must_use]
    pub fn verify(&self) -> StoreAudit {
        let report = verify_history(self.content.as_ref(), &self.registry);
        let mut audit = StoreAudit {
            admissions: report.substrate().admissions_verified(),
            records: report.records_decoded(),
            revisions: 0,
            problems: report
                .substrate()
                .findings()
                .iter()
                .cloned()
                .map(LoreError::from)
                .chain(report.findings().iter().cloned().map(LoreError::from))
                .collect(),
        };
        for revision in self.history.revisions() {
            match self.check_derived_identity(revision) {
                Ok(()) => audit.revisions += 1,
                Err(problem) => audit.problems.push(problem),
            }
        }
        // The rebuildable content index is audited last and as metadata only:
        // a diverging entry is an index defect, never a claim about content,
        // whose own verification is the walks above. A content value the
        // index check cannot read still surfaces under the content taxonomy,
        // because that failure belongs to the immutable store rather than to
        // its lookup accelerator.
        match verify_local_content_index(self.content.as_ref(), &self.registry.content_index()) {
            Ok(defects) => audit.problems.extend(defects.into_iter().map(|defect| {
                LoreError::new(
                    CONTENT_INDEX_LOCATION,
                    LoreErrorKind::ContentIndexDefect(defect),
                )
            })),
            Err(problem) => audit.problems.push(problem.into()),
        }
        audit
    }

    /// Every revision whose exact authored bytes equal `definition_text`, in
    /// canonical identity order.
    ///
    /// Exact content equality establishes correspondence only. It does not
    /// identify which historical observation, if any, supplied these bytes and
    /// never creates ancestry or provenance authority.
    #[must_use]
    pub fn revisions_with_exact_content(
        &self,
        definition_text: ContentDigest,
    ) -> Vec<RitualRevisionId> {
        let mut matches: Vec<RitualRevisionId> = self
            .history
            .revisions()
            .filter(|revision| revision.document_snapshot() == definition_text)
            .map(RitualRevision::id)
            .collect();
        matches.sort_unstable();
        matches
    }

    /// The exact authored bytes one revision names.
    ///
    /// # Errors
    ///
    /// Returns the storage failure when the definition is absent from the CAS or
    /// does not verify under the digest that named it.
    pub fn definition_of(&self, revision: &RitualRevision) -> LoreResult<Vec<u8>> {
        Ok(self.content.load(&revision.document_snapshot())?)
    }

    /// Resolves one project binding into the durable identities it names.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::BindingUntracked`] when the binding names no
    /// Grimoire, [`HistoryErrorKind::RecordKindMismatch`] when a reference names
    /// the wrong record family, [`LoreErrorKind::NoDefaultBloodline`] when the
    /// binding maintains no continuation,
    /// [`HistoryErrorKind::UnknownReferent`] when this history does not hold
    /// what the binding names, and
    /// [`HistoryErrorKind::AdvanceTargetOutsideGrimoire`] when the two
    /// references are individually valid but do not belong together.
    pub fn resolve(&self, alias: &str, binding: &RitualBinding) -> LoreResult<BoundRitual> {
        let grimoire = GrimoireId::adopt(alias, tracked_grimoire(alias, binding)?)?;
        let bloodline = binding.default_bloodline.ok_or_else(|| {
            LoreError::new(alias, LoreErrorKind::NoDefaultBloodline(alias.to_owned()))
        })?;
        let bloodline = BloodlineId::adopt(alias, bloodline)?;
        self.require_held(alias, grimoire.as_record_id())?;
        self.require_held(alias, bloodline.as_record_id())?;
        // A Bloodline is a continuation *through one Grimoire*, so a binding
        // naming one Grimoire and another's Bloodline is incoherent. Refusing it
        // here says exactly that, instead of letting it surface later as a
        // confusing cross-Grimoire parentage refusal on the author's next edit.
        if self
            .history
            .bloodline(bloodline)
            .is_some_and(|held| held.grimoire() != grimoire)
        {
            return Err(
                HistoryError::new(alias, HistoryErrorKind::AdvanceTargetOutsideGrimoire).into(),
            );
        }
        Ok(BoundRitual {
            alias: alias.to_owned(),
            grimoire,
            bloodline,
        })
    }

    /// The Grimoire one binding names, without requiring a continuation.
    ///
    /// # Errors
    ///
    /// As [`Self::resolve`], minus the continuation requirement.
    pub fn resolve_grimoire(&self, alias: &str, binding: &RitualBinding) -> LoreResult<GrimoireId> {
        let grimoire = GrimoireId::adopt(alias, tracked_grimoire(alias, binding)?)?;
        self.require_held(alias, grimoire.as_record_id())?;
        Ok(grimoire)
    }

    fn require_held(&self, alias: &str, id: RecordId) -> LoreResult<()> {
        let held = match id.kind() {
            giwri_domain::RecordKind::Grimoire => GrimoireId::adopt(alias, id)
                .is_ok_and(|grimoire| self.history.grimoire(grimoire).is_some()),
            _ => BloodlineId::adopt(alias, id)
                .is_ok_and(|bloodline| self.history.bloodline(bloodline).is_some()),
        };
        if held {
            Ok(())
        } else {
            Err(HistoryError::new(alias, HistoryErrorKind::UnknownReferent(id)).into())
        }
    }

    /// The revision the author's selection expectation resolves to, and the
    /// exact advancement frontier that expectation observed.
    fn observed_selection(
        &self,
        bound: &BoundRitual,
        expected: Option<RitualRevisionId>,
    ) -> LoreResult<(RitualRevisionId, ObservedFrontier)> {
        let selection = scion(&self.history, bound.bloodline);
        // Once a succession has rival claimants, ordinary advancement is
        // unavailable until it is explicitly reconciled — and a reconciliation
        // must observe the *entire* rival frontier it resolves, which is not
        // something an ordinary authoring command may do on the author's
        // behalf. `Selection::resolved` is the one statement of that rule.
        let current = selection.resolved(bound.bloodline.to_string())?;
        let frontier = advance_frontier(&self.history, bound.bloodline);

        let Some(expected) = expected else {
            // No expectation: the author observed whatever this replica
            // currently resolves to.
            let current = current
                .ok_or_else(|| LoreError::new(&bound.alias, LoreErrorKind::BloodlineUnselected))?;
            return Ok((
                current,
                ObservedFrontier::from_canonical(bound.bloodline.to_string(), frontier)?,
            ));
        };

        if current == Some(expected) {
            return Ok((
                expected,
                ObservedFrontier::from_canonical(bound.bloodline.to_string(), frontier)?,
            ));
        }

        // The expectation is not current. It is still legitimate authoring
        // context if this Bloodline ever selected it: the author worked from
        // what they saw, and preserving that is the whole point.
        let superseded: Vec<BloodlineAdvanceId> = self
            .history
            .advances_of(bound.bloodline)
            .into_iter()
            .filter(|advance| advance.target() == expected)
            .map(BloodlineAdvance::id)
            .collect();
        if superseded.is_empty() {
            return Err(LoreError::new(
                &bound.alias,
                LoreErrorKind::ExpectedScionMismatch {
                    expected: expected.to_string(),
                    found: selection
                        .claimants()
                        .iter()
                        .map(ToString::to_string)
                        .collect(),
                },
            ));
        }
        Ok((
            expected,
            ObservedFrontier::observe(bound.bloodline.to_string(), superseded)?,
        ))
    }

    /// Records the selection half of a composed operation, keeping the already
    /// recorded revision truthful whatever it decides.
    fn advance_onto(
        &mut self,
        authority: &AuthorityContext,
        bound: &BoundRitual,
        revision: &RitualRevision,
        observed: ObservedFrontier,
        rivals: RivalPolicy,
    ) -> AdvanceOutcome {
        let advance = BloodlineAdvance::new(
            BloodlineAdvanceId::generate(),
            bound.bloodline,
            revision.id(),
            observed,
            authority.clone(),
        );
        let stale = self.history.check_advance(&advance).is_err();
        if stale && rivals == RivalPolicy::Refuse {
            return AdvanceOutcome::Refused(Box::new(
                HistoryError::new(
                    advance.id().to_string(),
                    HistoryErrorKind::StaleObservedFrontier,
                )
                .into(),
            ));
        }
        match record_observation(
            self.content.as_ref(),
            &self.registry,
            &mut self.history,
            &HistoryRecord::BloodlineAdvance(advance.clone()),
        ) {
            Ok(_) if stale => AdvanceOutcome::RivalCreated(advance.id()),
            Ok(_) => AdvanceOutcome::Advanced(advance.id()),
            Err(fault) => AdvanceOutcome::Refused(Box::new(fault.into())),
        }
    }

    /// Establishes a Grimoire and its Root, then optionally a continuation.
    fn establish(
        &mut self,
        authority: &AuthorityContext,
        label: Option<&Name>,
        identity: &DocumentIdentity,
        text: &str,
        source: Option<SourceEvidence>,
    ) -> LoreResult<RitualRegistration> {
        let grimoire_id = GrimoireId::generate();
        let label = label.map(|name| {
            HistoryName::new(grimoire_id.to_string(), name.as_str())
                .expect("a validated Ritual name satisfies the history-name constraints")
        });
        let grimoire = Grimoire::new(grimoire_id, authority.clone(), label.clone());
        let root = self.build_revision(
            grimoire_id,
            Ancestry::Root,
            identity,
            authority,
            source,
            text,
        )?;
        establish_grimoire(
            self.content.as_ref(),
            &self.registry,
            &mut self.history,
            grimoire,
            root.clone(),
        )?;

        let mut registration = RitualRegistration {
            grimoire: grimoire_id,
            root_revision: Box::new(root.clone()),
            continuation: None,
            incomplete: None,
        };
        if label.is_none() {
            // A preservation-only import maintains no continuation: the
            // revision is preserved forever and continued by nothing.
            return Ok(registration);
        }
        match self.begin_continuation(authority, grimoire_id, &root) {
            Ok(continuation) => registration.continuation = Some(continuation),
            Err(fault) => registration.incomplete = Some(fault),
        }
        Ok(registration)
    }

    /// Creates a Bloodline and records its first selection, as two separate
    /// finalizations after the atomic Grimoire pair.
    fn begin_continuation(
        &mut self,
        authority: &AuthorityContext,
        grimoire: GrimoireId,
        root: &RitualRevision,
    ) -> LoreResult<Continuation> {
        let bloodline = Bloodline::new(
            BloodlineId::generate(),
            grimoire,
            HistoryName::new(grimoire.to_string(), DEFAULT_BLOODLINE_NAME)?,
            authority.clone(),
        );
        self.history.check_bloodline_creation(&bloodline)?;
        let id = bloodline.id();
        record_observation(
            self.content.as_ref(),
            &self.registry,
            &mut self.history,
            &HistoryRecord::Bloodline(bloodline),
        )?;

        let advance = BloodlineAdvance::new(
            BloodlineAdvanceId::generate(),
            id,
            root.id(),
            ObservedFrontier::first_selection(),
            authority.clone(),
        );
        let advance_id = advance.id();
        record_observation(
            self.content.as_ref(),
            &self.registry,
            &mut self.history,
            &HistoryRecord::BloodlineAdvance(advance),
        )?;
        Ok(Continuation {
            bloodline: id,
            advance: advance_id,
        })
    }

    /// Preserves the definition and records one `RitualRevision` naming it.
    fn record_revision(
        &mut self,
        authority: &AuthorityContext,
        grimoire: GrimoireId,
        ancestry: Ancestry,
        identity: &DocumentIdentity,
        text: &str,
    ) -> LoreResult<RitualRevision> {
        let revision = self.build_revision(grimoire, ancestry, identity, authority, None, text)?;
        record_observation(
            self.content.as_ref(),
            &self.registry,
            &mut self.history,
            &HistoryRecord::RitualRevision(revision.clone()),
        )?;
        Ok(revision)
    }

    /// Preserves the exact authored bytes, then builds the observation naming
    /// them.
    ///
    /// Preserve completes before the record that names it is ever admitted,
    /// which is the ordering law the substrate enforces structurally: the
    /// registry accepts only content whose Preserve returned.
    fn build_revision(
        &self,
        grimoire: GrimoireId,
        ancestry: Ancestry,
        identity: &DocumentIdentity,
        authority: &AuthorityContext,
        source: Option<SourceEvidence>,
        text: &str,
    ) -> LoreResult<RitualRevision> {
        let preserved = self
            .content
            .preserve(DigestDomain::DefinitionText, text.as_bytes())?;
        let id = RitualRevisionId::generate();
        Ok(RitualRevision::new(
            id,
            grimoire,
            ancestry,
            preserved.digest(),
            normalized_domains(id, identity),
            normalization_schema(identity),
            authority.clone(),
            None,
            source,
        )
        .expect("the snapshot was just preserved in the definition-text domain"))
    }

    fn require_revision(&self, id: RitualRevisionId) -> LoreResult<RitualRevision> {
        self.history.revision(id).cloned().ok_or_else(|| {
            HistoryError::new(
                id.to_string(),
                HistoryErrorKind::UnknownReferent(id.as_record_id()),
            )
            .into()
        })
    }

    /// The one place a revision's derived identity claims are checked against
    /// the definition it names.
    ///
    /// A revision's normalized digests and normalization schema are *derived*
    /// from its authored bytes, so they are never taken on trust: a record whose
    /// claims do not recompute would answer every later divergence comparison
    /// with a lie. Exhaustive verification goes through this, so a forged claim
    /// fails the same way whichever door it arrived through.
    ///
    /// # Errors
    ///
    /// Returns the storage failure when the definition is unavailable, and the
    /// identity rejection when the preserved bytes are not a document or do not
    /// compute to what the record declares.
    pub fn check_derived_identity(&self, revision: &RitualRevision) -> LoreResult<()> {
        let location = revision.id().to_string();
        let recorded = revision.normalization_schema().to_string();
        if recorded != NORMALIZATION_SCHEMA {
            return Err(LoreError::new(
                format!("{location}:normalization_schema"),
                LoreErrorKind::UnsupportedNormalizationSchema {
                    recorded,
                    supported: NORMALIZATION_SCHEMA,
                },
            ));
        }
        let bytes = self.definition_of(revision)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| not_a_document(&location))?;
        let identity = identity_of(&location, text)?;
        let claimed = revision.normalized();
        let recomputed = normalized_domains(revision.id(), &identity);
        if claimed != &recomputed {
            return Err(HistoryError::new(
                format!("{location}:normalized"),
                HistoryErrorKind::MalformedMemberValue(
                    "the record's normalized identities are not what the definition it names computes to".to_owned(),
                ),
            )
            .into());
        }
        Ok(())
    }
}

fn engine_root(project_root: &Path) -> PathBuf {
    project_root.join(EnginePrivateRoot::giwri_state().location().as_str())
}

fn registry_file(project_root: &Path) -> PathBuf {
    engine_root(project_root)
        .join("store")
        .join("registry.giwri")
}

/// The normalized domains one working document pins, checked into their
/// identity domains by the frozen record shape.
fn normalized_domains(id: RitualRevisionId, identity: &DocumentIdentity) -> NormalizedDomains {
    NormalizedDomains::new(
        format!("{id}:normalized"),
        identity.normalized_definition(),
        identity.normalized_fault_overlay(),
        identity.normalized_run_metadata(),
    )
    .expect("a document identity's digests are already in the domains this pins")
}

/// The authored-surface version whose normalizer produced `identity`: the
/// version a revision records, so a later build that normalizes another
/// surface refuses to verify it rather than recomputing it under the wrong
/// normalizer (owner decision 2026-11-27).
fn normalization_schema(identity: &DocumentIdentity) -> SchemaVersion {
    SchemaVersion::new(identity.normalization_schema())
        .expect("every normalizer names a well-formed surface version")
}

/// The Grimoire a binding names, or the refusal that it is untracked.
///
/// This is the one place an untracked binding is refused. Every history
/// operation that needs a binding's Grimoire reaches it through here, and a
/// caller may ask it before any store exists.
///
/// # Errors
///
/// Returns [`LoreErrorKind::BindingUntracked`], located at `alias`, when the
/// binding names no Grimoire.
pub fn tracked_grimoire(alias: &str, binding: &RitualBinding) -> LoreResult<RecordId> {
    binding
        .grimoire
        .ok_or_else(|| LoreError::new(alias, LoreErrorKind::BindingUntracked(alias.to_owned())))
}

/// The identities of `text`.
fn identity_of(location: &str, text: &str) -> LoreResult<DocumentIdentity> {
    DocumentIdentity::compute(text)
        .map(|(identity, _)| identity)
        .map_err(|error| LoreError::new(location, LoreErrorKind::UnidentifiableDocument(error)))
}

/// Bytes that verify under their digest but are not text at all still have no
/// identity to check, and the reason names the same rejection a caller would
/// have seen from an unparseable file.
fn not_a_document(location: &str) -> LoreError {
    LoreError::new(
        location,
        LoreErrorKind::UnidentifiableDocument(
            DocumentIdentity::compute("").expect_err("empty text has no identity"),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_probe::{Probe, authority, identity, name};
    use giwri_domain::ENGINE_STATE_DIRECTORY;
    use giwri_history::{
        BloodlineAdvance, HistoryRecord, Selection, advance_frontier, scion, tethered,
    };
    use std::collections::BTreeSet;
    use std::fs;

    #[test]
    fn a_substrate_must_be_initialized_before_it_can_be_opened() {
        let directory = tempfile::TempDir::new().unwrap();
        let error = LoreStore::open(directory.path()).unwrap_err();
        assert_eq!(error.kind(), &LoreErrorKind::StoreNotInitialized);
        assert_eq!(error.code(), "store_not_initialized");
        assert_eq!(
            error.location(),
            directory
                .path()
                .join(ENGINE_STATE_DIRECTORY)
                .display()
                .to_string()
        );

        drop(LoreStore::initialize(directory.path()).unwrap());
        let opened = LoreStore::open(directory.path()).unwrap();
        assert!(opened.history().is_empty());
        assert!(format!("{opened:?}").contains("LoreStore"));
    }

    fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let source_path = entry.path();
            let destination_path = destination.join(entry.file_name());
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                fs::create_dir(&destination_path)?;
                copy_tree(&source_path, &destination_path)?;
            } else {
                fs::copy(&source_path, &destination_path)?;
            }
        }
        Ok(())
    }

    fn replica_branch_documents(label: &str) -> (String, String) {
        let first = Probe::BASE.replace("[\"make\"]", &format!("[\"make\", \"{label}-first\"]"));
        let second = first.replace(&format!("{label}-first"), &format!("{label}-tip"));
        (first, second)
    }

    fn record_branch_revision(
        store: &mut LoreStore,
        binding: &RitualBinding,
        document: &str,
    ) -> RitualRevisionId {
        let bound = store
            .resolve("ci", binding)
            .expect("the copied binding resolves");
        store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                document,
                &RecordIntent::ordinary(),
            )
            .expect("the isolated replica advances its own branch")
            .revision
            .id()
    }

    fn advance_for_target(
        store: &LoreStore,
        bloodline: BloodlineId,
        target: RitualRevisionId,
    ) -> BloodlineAdvance {
        store
            .history()
            .advances_of(bloodline)
            .into_iter()
            .find(|advance| advance.target() == target)
            .expect("each recorded revision has its own BloodlineAdvance")
            .clone()
    }

    struct BranchObservations {
        first_revision: RitualRevisionId,
        first_advance: giwri_history::BloodlineAdvanceId,
        tip_revision: RitualRevisionId,
        tip_advance: giwri_history::BloodlineAdvanceId,
        records: [HistoryRecord; 4],
    }

    fn branch_observations(
        store: &LoreStore,
        bloodline: BloodlineId,
        first: RitualRevisionId,
        tip: RitualRevisionId,
    ) -> BranchObservations {
        let first_advance = advance_for_target(store, bloodline, first);
        let tip_advance = advance_for_target(store, bloodline, tip);
        BranchObservations {
            first_revision: first,
            first_advance: first_advance.id(),
            tip_revision: tip,
            tip_advance: tip_advance.id(),
            records: [
                HistoryRecord::RitualRevision(
                    store
                        .history()
                        .revision(first)
                        .expect("the first branch revision is held")
                        .clone(),
                ),
                HistoryRecord::BloodlineAdvance(first_advance),
                HistoryRecord::RitualRevision(
                    store
                        .history()
                        .revision(tip)
                        .expect("the branch tip revision is held")
                        .clone(),
                ),
                HistoryRecord::BloodlineAdvance(tip_advance),
            ],
        }
    }

    fn held_history_records(
        store: &LoreStore,
        grimoire: GrimoireId,
        bloodline: BloodlineId,
    ) -> Vec<HistoryRecord> {
        let history = store.history();
        let mut records = vec![
            HistoryRecord::Grimoire(
                history
                    .grimoire(grimoire)
                    .expect("the replica holds the common Grimoire")
                    .clone(),
            ),
            HistoryRecord::Bloodline(
                history
                    .bloodline(bloodline)
                    .expect("the replica holds the common Bloodline")
                    .clone(),
            ),
        ];
        records.extend(history.revisions().cloned().map(HistoryRecord::from));
        records.extend(
            history
                .advances_of(bloodline)
                .into_iter()
                .cloned()
                .map(HistoryRecord::from),
        );
        records
    }

    fn preserve_revision_payload(
        source: &LoreStore,
        destination: &LoreStore,
        record: &HistoryRecord,
    ) {
        if let HistoryRecord::RitualRevision(revision) = record {
            let bytes = source
                .content()
                .load(&revision.document_snapshot())
                .expect("the source replica retains its exact DefinitionText");
            let preserved = destination
                .content()
                .preserve(giwri_domain::DigestDomain::DefinitionText, &bytes)
                .expect("copy the referenced immutable payload before its record");
            assert_eq!(
                preserved.digest(),
                revision.document_snapshot(),
                "content transfer preserves the logical identity"
            );
        }
    }

    #[derive(Clone, Copy)]
    struct ConvergenceExpectations {
        records: usize,
        revisions: usize,
        advances: usize,
        base_advance: giwri_history::BloodlineAdvanceId,
    }

    fn assert_reopened_convergence(
        destination_path: &Path,
        observations: &[BranchObservations],
        grimoire: GrimoireId,
        bloodline: BloodlineId,
        expected: ConvergenceExpectations,
    ) {
        let reopened = LoreStore::open(destination_path).expect("reopen merged history");
        let audit = reopened.verify();
        assert!(
            audit.is_clean(),
            "joined durable history verifies: {audit:?}"
        );
        assert_eq!(audit.records, expected.records);
        assert_eq!(audit.admissions, expected.records);
        assert_eq!(reopened.history().revisions().count(), expected.revisions);
        assert_eq!(
            reopened.history().advances_of(bloodline).len(),
            expected.advances
        );
        assert_eq!(reopened.history().bloodlines_of(grimoire).len(), 1);

        for branch in observations {
            let first = reopened
                .history()
                .advance(branch.first_advance)
                .expect("the first causal advance was reopened");
            let tip = reopened
                .history()
                .advance(branch.tip_advance)
                .expect("the branch tip advance was reopened");
            assert_eq!(first.target(), branch.first_revision);
            assert_eq!(
                first.observed_frontier().as_slice(),
                &[expected.base_advance]
            );
            assert_eq!(tip.target(), branch.tip_revision);
            assert_eq!(tip.observed_frontier().as_slice(), &[branch.first_advance]);
            assert_eq!(
                reopened
                    .history()
                    .revision(branch.tip_revision)
                    .expect("the branch tip revision was reopened")
                    .ancestry()
                    .intrinsic_parents(),
                &[branch.first_revision]
            );
        }

        let final_revisions: BTreeSet<_> = observations
            .iter()
            .map(|branch| branch.tip_revision)
            .collect();
        let final_advances: BTreeSet<_> = observations
            .iter()
            .map(|branch| branch.tip_advance)
            .collect();
        assert_eq!(
            advance_frontier(reopened.history(), bloodline),
            final_advances.into_iter().collect::<Vec<_>>()
        );
        assert_eq!(
            scion(reopened.history(), bloodline),
            Selection::Rival(final_revisions.into_iter().collect())
        );
    }

    #[test]
    fn three_copied_lore_replicas_admit_concurrent_descendants_and_reopen() {
        let Probe {
            directory: source_directory,
            store: source_store,
            grimoire,
            bloodline,
            ..
        } = Probe::new();
        let source_path = source_directory.path().to_path_buf();
        drop(source_store);

        // One byte-for-byte authored history becomes three isolated project
        // replicas plus the merge destination. The source handle is closed
        // before copying so each durable store begins from one stable snapshot.
        let directories: [tempfile::TempDir; 4] =
            std::array::from_fn(|_| tempfile::TempDir::new().expect("replica directory"));
        for directory in &directories {
            copy_tree(&source_path, directory.path()).expect("copy the durable base history");
        }
        let binding = RitualBinding {
            path: giwri_domain::LogicalPath::new("ci.toml").expect("portable binding path"),
            grimoire: Some(grimoire.as_record_id()),
            default_bloodline: Some(bloodline.as_record_id()),
            fill: std::collections::BTreeMap::new(),
        };

        let mut replicas: Vec<LoreStore> = directories[..3]
            .iter()
            .map(|directory| LoreStore::open(directory.path()).expect("open copied replica"))
            .collect();
        let mut observations = Vec::with_capacity(3);
        for (index, store) in replicas.iter_mut().enumerate() {
            let label = ["replica-a", "replica-b", "replica-c"][index];
            let (first_document, tip_document) = replica_branch_documents(label);
            let first = record_branch_revision(store, &binding, &first_document);
            let tip = record_branch_revision(store, &binding, &tip_document);
            observations.push(branch_observations(store, bloodline, first, tip));
        }

        // The destination itself is an independent byte-copy of the common
        // base. Replay copied shared observations as well as the three branches
        // in an interleaving that respects only each branch's explicit parents.
        let mut destination = LoreStore::open(directories[3].path()).expect("open merge target");
        let base_record_count = destination.history().len();
        let base_revision_count = destination.history().revisions().count();
        let base_advance_count = destination.history().advances_of(bloodline).len();
        let base_advance_id = destination.history().advances_of(bloodline)[0].id();
        let mut staged_records = observations
            .iter()
            .map(|branch| branch.records.iter())
            .collect::<Vec<_>>();
        for _ in 0..4 {
            for replica in [2, 0, 1] {
                let record = staged_records[replica]
                    .next()
                    .expect("each replica has four staged branch facts");
                preserve_revision_payload(&replicas[replica], &destination, record);
                destination
                    .admit(record)
                    .expect("the next explicit branch fact has all referents");
                destination
                    .admit(record)
                    .expect("repeating the copied observation is identity-idempotent");
            }
        }
        for replica in [1, 2, 0] {
            let mut copied = held_history_records(&replicas[replica], grimoire, bloodline);
            copied.reverse();
            for record in copied {
                destination
                    .admit(&record)
                    .expect("copied base and branch observations reconverge by identity");
            }
        }
        let expected_revisions = base_revision_count + observations.len() * 2;
        let expected_advances = base_advance_count + observations.len() * 2;
        let expected_records = base_record_count
            + observations
                .iter()
                .map(|branch| branch.records.len())
                .sum::<usize>();
        drop(destination);
        drop(replicas);
        assert_reopened_convergence(
            directories[3].path(),
            &observations,
            grimoire,
            bloodline,
            ConvergenceExpectations {
                records: expected_records,
                revisions: expected_revisions,
                advances: expected_advances,
                base_advance: base_advance_id,
            },
        );
    }

    /// The atomic pair, then two separate finalizations. `track` is porcelain
    /// over three authorities, not one operation pretending to be atomic.
    #[test]
    fn tracking_establishes_a_grimoire_its_root_and_a_continuation() {
        let probe = Probe::new();
        let history = probe.store.history();

        let root = history.revision(probe.root).expect("the Root is held");
        assert_eq!(root.grimoire(), probe.grimoire);
        assert_eq!(
            root.ancestry(),
            &Ancestry::Root,
            "the first revision affirmatively claims to be the Grimoire root"
        );
        assert!(root.is_root());
        assert_eq!(
            giwri_history::grimoire_root(history, probe.grimoire),
            Some(probe.root)
        );
        assert!(tethered(history, probe.root));
        assert_eq!(
            history
                .grimoire(probe.grimoire)
                .unwrap()
                .label()
                .map(ToString::to_string),
            Some("ci".to_owned())
        );
        assert_eq!(
            history.bloodline(probe.bloodline).unwrap().name().as_str(),
            DEFAULT_BLOODLINE_NAME
        );
        assert_eq!(probe.scion(), Selection::Scion(probe.root));
        assert_eq!(
            probe.store.definition_of(root).unwrap(),
            Probe::BASE.as_bytes(),
            "the exact authored bytes are preserved, not merely digested"
        );
        assert_eq!(
            history.len(),
            4,
            "a Grimoire, its Root, a Bloodline, and its first selection"
        );
    }

    /// The Grimoire and its Root share a durability boundary; the continuation
    /// does not. A registration reports which parts actually finalized.
    #[test]
    fn a_registration_reports_what_it_established() {
        let (directory, mut store) = Probe::bare();
        let registration = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .unwrap();
        assert!(registration.is_complete());
        assert!(registration.continuation.is_some());
        assert!(registration.incomplete.is_none());
        assert!(format!("{registration:?}").contains("RitualRegistration"));
        drop(directory);
    }

    #[test]
    fn a_project_may_track_any_number_of_rituals() {
        let (directory, mut store) = Probe::bare();
        let one = store
            .track(&authority(), &name("a"), "a.toml", Probe::BASE)
            .unwrap();
        let two = store
            .track(&authority(), &name("b"), "b.toml", &Probe::edited())
            .unwrap();
        assert_ne!(one.grimoire, two.grimoire);
        assert_ne!(one.root_revision.id(), two.root_revision.id());
        assert_eq!(store.history().len(), 8);
        drop(directory);
    }

    #[test]
    fn status_reports_two_level_divergence_against_the_scion() {
        let probe = Probe::new();
        let binding = probe.binding();
        for (text, expected) in [
            (Probe::BASE.to_owned(), Divergence::Clean),
            (Probe::commented(), Divergence::TextuallyDiverged),
            (
                Probe::edited(),
                Divergence::SemanticallyDiverged(vec![crate::DivergedDomain::Ritual]),
            ),
        ] {
            let status = probe
                .store
                .status(Some(("ci", &binding)), "ci.toml", &text)
                .unwrap();
            let bound = status.bound().expect("a bound path reports its binding");
            assert_eq!(bound.alias, "ci");
            assert_eq!(bound.grimoire, probe.grimoire);
            assert_eq!(
                status
                    .scion()
                    .expect("a resolved Bloodline reports one")
                    .id(),
                probe.root
            );
            assert_eq!(status.divergence(), Some(&expected));
            assert_eq!(
                status.definition_text(),
                Some(identity(Probe::BASE).definition_text()),
                "a resolved status stands against the Scion's own bytes"
            );
            assert_eq!(status.claimants(), []);
            assert_eq!(status.content_matches(), []);
        }
    }

    /// Exact content equality reports correspondence and never origin.
    #[test]
    fn an_unbound_document_reports_exact_content_correspondence_without_origin() {
        let probe = Probe::new();
        let matched = probe.store.status(None, "other.toml", Probe::BASE).unwrap();
        assert_eq!(matched.content_matches(), [probe.root]);
        assert_eq!(
            matched.definition_text(),
            Some(identity(Probe::BASE).definition_text())
        );
        assert!(matched.bound().is_none());
        assert!(matched.scion().is_none());
        assert!(matched.divergence().is_none());

        let unmatched = probe
            .store
            .status(None, "other.toml", &Probe::edited())
            .unwrap();
        assert_eq!(unmatched.content_matches(), []);
        assert_eq!(
            unmatched.definition_text(),
            Some(identity(&Probe::edited()).definition_text()),
            "the working identity is reported whether or not anything corresponds"
        );
    }

    #[test]
    fn exact_content_correspondence_reports_every_matching_revision() {
        let mut probe = Probe::new();
        let bound = probe.bound();
        let second = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                Probe::BASE,
                &RecordIntent {
                    expected: None,
                    identical: IdenticalContentPolicy::Record,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap()
            .revision
            .id();
        let mut expected = vec![probe.root, second];
        expected.sort_unstable();
        assert_eq!(
            probe
                .store
                .revisions_with_exact_content(identity(Probe::BASE).definition_text()),
            expected,
            "two observations of one byte sequence are two facts, both reported"
        );
    }

    #[test]
    fn a_document_with_no_identity_cannot_be_reported_on_or_recorded() {
        let mut probe = Probe::new();
        let binding = probe.binding();
        let bound = probe.bound();
        let grimoire = probe.grimoire;

        for error in [
            probe
                .store
                .status(Some(("ci", &binding)), "ci.toml", "not a document")
                .unwrap_err(),
            probe
                .store
                .record(
                    &authority(),
                    &bound,
                    "ci.toml",
                    "not a document",
                    &RecordIntent {
                        expected: None,
                        identical: IdenticalContentPolicy::Refuse,
                        rivals: RivalPolicy::Refuse,
                    },
                )
                .unwrap_err(),
            probe
                .store
                .snapshot_unresolved(&authority(), grimoire, "ci.toml", "not a document")
                .unwrap_err(),
        ] {
            assert_eq!(error.location(), "ci.toml");
            assert_eq!(error.code(), "unidentifiable_document");
        }

        let imported = probe
            .store
            .import(
                &authority(),
                "import",
                "not a document",
                &ImportPlan::PreserveApocryphal,
            )
            .unwrap_err();
        assert_eq!(imported.location(), "import");
    }

    #[test]
    fn recording_creates_an_authoring_observation_and_advances_the_bloodline() {
        let mut probe = Probe::new();
        let bound = probe.bound();
        let outcome = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::edited(),
                &RecordIntent {
                    expected: None,
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap();

        assert!(outcome.is_complete());
        assert!(matches!(outcome.advance, AdvanceOutcome::Advanced(_)));
        assert_eq!(
            outcome.revision.ancestry().intrinsic_parents(),
            [probe.root],
            "the truthful authoring parent is the revision the author built on"
        );
        assert_eq!(outcome.revision.grimoire(), probe.grimoire);
        assert_eq!(probe.scion(), Selection::Scion(outcome.revision.id()));
        assert_eq!(
            probe
                .store
                .status(Some(("ci", &probe.binding())), "ci.toml", &Probe::edited())
                .unwrap(),
            RitualStatus::Tracked {
                bound,
                scion: outcome.revision.clone(),
                divergence: Divergence::Clean,
            }
        );
    }

    /// Owner decision 2026-11-27: a revision records the normalization schema
    /// that produced it, and a schema this build has no normalizer for fails
    /// verification closed, naming the schema, rather than being recomputed
    /// under another surface's normalizer. Cross-schema lineage and an
    /// explicit, recorded schema migration are deferred (`DEFERRED.md`).
    #[test]
    fn a_revision_under_a_schema_this_build_cannot_normalize_fails_closed() {
        let probe = Probe::new();
        let root = probe.store.history().revision(probe.root).unwrap().clone();
        assert_eq!(
            root.normalization_schema().to_string(),
            NORMALIZATION_SCHEMA
        );
        assert!(probe.store.check_derived_identity(&root).is_ok());
        let foreign = RitualRevision::new(
            root.id(),
            root.grimoire(),
            root.ancestry().clone(),
            root.document_snapshot(),
            root.normalized().clone(),
            SchemaVersion::new("0.5.1").unwrap(),
            authority(),
            None,
            None,
        )
        .unwrap();
        let error = probe.store.check_derived_identity(&foreign).unwrap_err();
        assert!(error.location().ends_with(":normalization_schema"));
        assert_eq!(error.kind().code(), "unsupported_normalization_schema");
        assert!(
            error
                .to_string()
                .contains("normalized under schema 0.5.1, and this build normalizes only 0.6.0"),
            "{error}"
        );
    }

    /// A Ritual is tracked from its own Root, and a revision whose derived
    /// claims are not what its definition computes to is not vouched for.
    #[test]
    fn a_tracked_ritual_has_its_derived_claims_checked() {
        let (_directory, mut store) = Probe::bare();
        let registration = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .unwrap();
        let root = registration.root_revision;
        assert_eq!(
            root.normalization_schema().to_string(),
            giwri_grammar::SCHEMA_VERSION
        );
        assert_eq!(
            root.normalized().ritual(),
            identity(Probe::BASE).normalized_definition()
        );
        assert!(store.check_derived_identity(&root).is_ok());
        let mislabelled = RitualRevision::new(
            root.id(),
            root.grimoire(),
            root.ancestry().clone(),
            root.document_snapshot(),
            normalized_domains(root.id(), &identity(&Probe::edited())),
            root.normalization_schema(),
            authority(),
            None,
            None,
        )
        .unwrap();
        let error = store.check_derived_identity(&mislabelled).unwrap_err();
        assert!(error.location().ends_with(":normalized"));
    }

    /// The M1 compare-and-set refused before any record was constructed. That
    /// was the wrong shape: a stale expectation never made the authoring
    /// observation false. The revision is now recorded either way, and only the
    /// *selection* is governed by the stale-frontier rules.
    #[test]
    fn a_stale_expectation_preserves_the_revision_and_refuses_only_the_advance() {
        let mut probe = Probe::new();
        let stale = probe.root;
        let winner = probe.record(&Probe::edited());
        assert_eq!(probe.scion(), Selection::Scion(winner));

        let bound = probe.bound();
        let outcome = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::commented(),
                &RecordIntent {
                    expected: Some(stale),
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap();

        assert!(!outcome.is_complete());
        assert_eq!(
            outcome
                .advance
                .refusal()
                .expect("a stale frontier refuses the advance")
                .code(),
            "stale_observed_frontier"
        );
        assert!(outcome.advance.advance().is_none());
        assert_eq!(
            outcome.revision.ancestry().intrinsic_parents(),
            [stale],
            "the author's actual parent is preserved, never rewritten to the newer Scion"
        );
        assert_eq!(
            probe.scion(),
            Selection::Scion(winner),
            "a refused advance moves nothing"
        );
        assert!(
            probe
                .store
                .history()
                .revision(outcome.revision.id())
                .is_some(),
            "the truthful authoring observation survives the refusal"
        );
    }

    /// Proceeding from a known stale frontier is a legitimate choice, and it
    /// produces exactly what the model says it produces.
    #[test]
    fn an_accepted_stale_expectation_creates_rival_scion_claimants() {
        let mut probe = Probe::new();
        let stale = probe.root;
        let winner = probe.record(&Probe::edited());

        let bound = probe.bound();
        let outcome = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::commented(),
                &RecordIntent {
                    expected: Some(stale),
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Accept,
                },
            )
            .unwrap();
        assert!(outcome.advance.created_a_rival());
        assert!(outcome.advance.advance().is_some());
        assert!(
            outcome.advance.refusal().is_none(),
            "a selection that happened is not a refusal"
        );

        let mut expected = vec![winner, outcome.revision.id()];
        expected.sort_unstable();
        assert_eq!(probe.scion(), Selection::Rival(expected.clone()));

        let status = probe
            .store
            .status(Some(("ci", &probe.binding())), "ci.toml", Probe::BASE)
            .unwrap();
        assert_eq!(status.claimants(), expected);
        assert!(
            status.definition_text().is_none(),
            "a divergent succession stands against no single revision"
        );
        assert!(status.scion().is_none());
    }

    /// Once a succession has diverged, ordinary advancement is unavailable: a
    /// reconciliation must observe the whole rival frontier it resolves.
    #[test]
    fn an_ordinary_record_against_a_divergent_bloodline_is_refused() {
        let mut probe = Probe::new();
        let stale = probe.root;
        probe.record(&Probe::edited());
        let bound = probe.bound();
        probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::commented(),
                &RecordIntent {
                    expected: Some(stale),
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Accept,
                },
            )
            .unwrap();

        for expectation in [None, Some(stale)] {
            let error = probe
                .store
                .record(
                    &authority(),
                    &bound,
                    "ci.toml",
                    Probe::BASE,
                    &RecordIntent {
                        expected: expectation,
                        identical: IdenticalContentPolicy::Record,
                        ..RecordIntent::ordinary()
                    },
                )
                .unwrap_err();
            assert_eq!(error.code(), "divergent_bloodline");
        }
    }

    #[test]
    fn an_expectation_this_bloodline_never_selected_records_nothing() {
        let mut probe = Probe::new();
        let foreign = probe
            .store
            .track(&authority(), &name("other"), "o.toml", &Probe::edited())
            .unwrap()
            .root_revision
            .id();
        let held = probe.store.history().len();
        let bound = probe.bound();
        let error = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::commented(),
                &RecordIntent {
                    expected: Some(foreign),
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap_err();
        assert_eq!(error.code(), "expected_head_mismatch");
        assert_eq!(
            error.kind(),
            &LoreErrorKind::ExpectedScionMismatch {
                expected: foreign.to_string(),
                found: vec![probe.root.to_string()],
            }
        );
        assert_eq!(
            probe.store.history().len(),
            held,
            "an expectation that never held records nothing at all"
        );
    }

    #[test]
    fn a_bloodline_that_has_selected_nothing_has_no_scion_to_build_on() {
        let mut probe = Probe::new();
        let bloodline = Bloodline::new(
            BloodlineId::generate(),
            probe.grimoire,
            HistoryName::new("probe", "second").unwrap(),
            authority(),
        );
        let second = bloodline.id();
        probe
            .store
            .admit(&HistoryRecord::Bloodline(bloodline))
            .unwrap();

        let bound = BoundRitual {
            alias: "ci".to_owned(),
            grimoire: probe.grimoire,
            bloodline: second,
        };
        assert_eq!(
            scion(probe.store.history(), second),
            Selection::Unselected,
            "a Bloodline may validly exist before any selection"
        );
        let error = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::edited(),
                &RecordIntent {
                    expected: None,
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap_err();
        assert_eq!(error.code(), "bloodline_unselected");

        let binding = RitualBinding {
            default_bloodline: Some(second.as_record_id()),
            ..probe.binding()
        };
        let status = probe
            .store
            .status(Some(("ci", &binding)), "ci.toml", Probe::BASE)
            .unwrap();
        assert_eq!(
            status.definition_text(),
            Some(identity(Probe::BASE).definition_text())
        );
        assert!(status.bound().is_some());
        assert!(status.scion().is_none());
    }

    #[test]
    fn an_identical_record_must_be_deliberate() {
        let mut probe = Probe::new();
        let bound = probe.bound();
        let held = probe.store.history().len();
        let error = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                Probe::BASE,
                &RecordIntent {
                    expected: None,
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap_err();
        assert_eq!(error.code(), "identical_content");
        assert_eq!(error.location(), "ci.toml");
        assert_eq!(probe.store.history().len(), held);

        let outcome = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                Probe::BASE,
                &RecordIntent {
                    expected: None,
                    identical: IdenticalContentPolicy::Record,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .unwrap();
        assert!(outcome.is_complete());
        assert_eq!(
            outcome.revision.document_snapshot(),
            identity(Probe::BASE).definition_text()
        );
    }

    #[test]
    fn a_binding_must_name_identities_this_history_actually_holds() {
        let probe = Probe::new();
        let (other, mut elsewhere) = Probe::bare();
        let foreign = elsewhere
            .track(&authority(), &name("x"), "x.toml", Probe::BASE)
            .unwrap();

        let unknown = probe
            .store
            .resolve(
                "ci",
                &RitualBinding {
                    grimoire: Some(foreign.grimoire.as_record_id()),
                    ..probe.binding()
                },
            )
            .unwrap_err();
        assert_eq!(unknown.code(), "unknown_referent");

        let unbound = probe
            .store
            .resolve("ci", &probe.binding_without_bloodline())
            .unwrap_err();
        assert_eq!(unbound.code(), "no_default_bloodline");
        assert_eq!(
            probe
                .store
                .resolve_grimoire("ci", &probe.binding_without_bloodline())
                .unwrap(),
            probe.grimoire,
            "a Grimoire may be consumed without maintaining a continuation"
        );
        assert_eq!(
            probe
                .store
                .resolve_grimoire(
                    "ci",
                    &RitualBinding {
                        grimoire: Some(foreign.grimoire.as_record_id()),
                        ..probe.binding()
                    }
                )
                .unwrap_err()
                .code(),
            "unknown_referent"
        );
        drop(other);
    }

    /// An untracked binding names a file and no history, so everything that
    /// needs its Grimoire refuses it with the command that starts one.
    #[test]
    fn an_untracked_binding_is_refused_with_a_hint_to_track_it() {
        let probe = Probe::new();
        let untracked = RitualBinding {
            grimoire: None,
            default_bloodline: None,
            ..probe.binding()
        };
        let refusals = [
            probe.store.resolve("ci", &untracked).unwrap_err(),
            probe.store.resolve_grimoire("ci", &untracked).unwrap_err(),
            probe
                .store
                .status(Some(("ci", &untracked)), "ci.toml", Probe::BASE)
                .unwrap_err(),
        ];
        for refusal in refusals {
            assert_eq!(refusal.code(), "binding_untracked");
            assert_eq!(refusal.location(), "ci");
            assert!(
                refusal.to_string().contains("giwri ritual track"),
                "{refusal}"
            );
        }
    }

    #[test]
    fn a_binding_reference_must_name_the_record_family_it_stands_for() {
        let probe = Probe::new();
        let swapped = RitualBinding {
            grimoire: Some(probe.bloodline.as_record_id()),
            ..probe.binding()
        };
        assert_eq!(
            probe.store.resolve("ci", &swapped).unwrap_err().code(),
            "record_kind_mismatch"
        );
        assert_eq!(
            probe
                .store
                .resolve(
                    "ci",
                    &RitualBinding {
                        default_bloodline: Some(probe.grimoire.as_record_id()),
                        ..probe.binding()
                    }
                )
                .unwrap_err()
                .code(),
            "record_kind_mismatch"
        );
    }

    /// A raw edit is not "no history". It is history whose placement has not
    /// been reconciled — and placement is an ancestry fact alone.
    #[test]
    fn a_raw_edit_is_preserved_as_an_unresolved_revision_without_moving_a_scion() {
        let mut probe = Probe::new();
        let grimoire = probe.grimoire;
        let revision = probe
            .store
            .snapshot_unresolved(&authority(), grimoire, "ci.toml", &Probe::edited())
            .unwrap();

        assert_eq!(revision.ancestry(), &Ancestry::Unresolved);
        assert_eq!(revision.grimoire(), probe.grimoire);
        assert_eq!(revision.ancestry().intrinsic_parents(), []);
        assert_eq!(
            probe.scion(),
            Selection::Scion(probe.root),
            "preserving a raw edit selects nothing"
        );
        assert_eq!(
            probe.store.definition_of(&revision).unwrap(),
            Probe::edited().as_bytes()
        );
        assert!(
            !tethered(probe.store.history(), revision.id()),
            "its placement into root-connected ancestry is unresolved"
        );

        let frontier = ObservedFrontier::from_canonical(
            "probe",
            advance_frontier(probe.store.history(), probe.bloodline),
        )
        .unwrap();
        let refused = probe
            .store
            .admit(&HistoryRecord::BloodlineAdvance(BloodlineAdvance::new(
                BloodlineAdvanceId::generate(),
                probe.bloodline,
                revision.id(),
                frontier,
                authority(),
            )))
            .unwrap_err();
        assert_eq!(
            refused.code(),
            "advance_target_untethered",
            "an untethered revision cannot participate in a Bloodline"
        );
    }

    #[test]
    fn an_unknown_definition_is_preserved_as_an_apocryphal_root_continued_by_nothing() {
        let (directory, mut store) = Probe::bare();
        let outcome = store
            .import(
                &authority(),
                "import",
                Probe::BASE,
                &ImportPlan::PreserveApocryphal,
            )
            .unwrap();
        assert_eq!(outcome.content_matches(), []);
        let registration = outcome
            .registration()
            .expect("an unknown definition is preserved apocryphally");
        assert!(registration.root_revision.is_root());
        assert!(
            registration.continuation.is_none(),
            "an apocryphal import maintains no continuation: preserved forever, continued by nothing"
        );
        assert!(registration.is_complete());
        assert!(
            registration
                .root_revision
                .source()
                .is_some_and(|source| source.origin().as_str().contains("apocryphal")),
            "provenance is recorded as evidence, never inferred from content"
        );
        assert!(
            registration.root_revision.authorship().is_none(),
            "importing pre-existing bytes never assigns authorship to the importer"
        );
        assert_eq!(store.history().len(), 2);
        drop(directory);
    }

    #[test]
    fn a_preservation_only_import_reports_correspondence_without_recording() {
        let mut probe = Probe::new();
        let held = probe.store.history().len();
        let outcome = probe
            .store
            .import(
                &authority(),
                "import",
                Probe::BASE,
                &ImportPlan::PreserveApocryphal,
            )
            .unwrap();
        assert_eq!(outcome.content_matches(), [probe.root]);
        assert!(outcome.registration().is_none());
        assert_eq!(probe.store.history().len(), held, "nothing was recorded");
    }

    #[test]
    fn an_import_may_establish_a_grimoire_with_a_maintained_continuation() {
        let mut probe = Probe::new();
        let outcome = probe
            .store
            .import(
                &authority(),
                "import",
                &Probe::edited(),
                &ImportPlan::EstablishNewRoot {
                    name: name("borrowed"),
                },
            )
            .unwrap();
        let registration = outcome.registration().expect("a new root is established");
        assert_ne!(registration.grimoire, probe.grimoire);
        assert!(registration.continuation.is_some());
        assert!(registration.root_revision.source().is_some());
    }

    /// Equal bytes are correspondence evidence, never provenance. A new root
    /// over already-known bytes is a distinct historical observation.
    #[test]
    fn exact_content_does_not_supply_provenance_to_a_new_root() {
        let mut probe = Probe::new();
        let outcome = probe
            .store
            .import(
                &authority(),
                "import",
                Probe::BASE,
                &ImportPlan::EstablishNewRoot { name: name("copy") },
            )
            .unwrap();
        let registration = outcome.registration().expect("a new root is established");
        assert_ne!(registration.grimoire, probe.grimoire);
        assert_ne!(registration.root_revision.id(), probe.root);
        assert_eq!(
            registration.root_revision.document_snapshot(),
            identity(Probe::BASE).definition_text(),
            "the two observations share content identity and nothing else"
        );
    }

    /// Copied observations reconverge by identity; the same identity naming a
    /// different body is an integrity failure that changes nothing.
    #[test]
    fn records_reconverge_by_identity_and_refuse_a_divergent_body() {
        let mut probe = Probe::new();
        let root = probe.store.history().revision(probe.root).unwrap().clone();
        let record = HistoryRecord::RitualRevision(root.clone());
        assert!(probe.store.holds(&record));
        let held = probe.store.history().len();
        probe.store.admit(&record).unwrap();
        assert_eq!(probe.store.history().len(), held);

        let forged = HistoryRecord::RitualRevision(
            RitualRevision::new(
                root.id(),
                root.grimoire(),
                Ancestry::Unresolved,
                root.document_snapshot(),
                root.normalized().clone(),
                root.normalization_schema(),
                root.authority().clone(),
                None,
                None,
            )
            .unwrap(),
        );
        assert!(!probe.store.holds(&forged));
        assert_eq!(
            probe.store.admit(&forged).unwrap_err().code(),
            "divergent_record_body"
        );
    }

    /// The intra-Grimoire ancestry law, through the one trusted validator.
    #[test]
    fn ritual_revision_ancestry_never_crosses_a_grimoire_boundary() {
        let mut probe = Probe::new();
        let other = probe
            .store
            .track(&authority(), &name("other"), "o.toml", &Probe::edited())
            .unwrap();
        let working = identity(&Probe::commented());
        let preserved = probe
            .store
            .content()
            .preserve(DigestDomain::DefinitionText, Probe::commented().as_bytes())
            .unwrap();
        let id = RitualRevisionId::generate();
        let forged = RitualRevision::new(
            id,
            probe.grimoire,
            Ancestry::Parents(ParentSet::assert("forged", vec![other.root_revision.id()]).unwrap()),
            preserved.digest(),
            normalized_domains(id, &working),
            normalization_schema(&identity(Probe::BASE)),
            authority(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            probe
                .store
                .admit(&HistoryRecord::RitualRevision(forged))
                .unwrap_err()
                .code(),
            "cross_grimoire_parent"
        );
    }

    #[test]
    fn verifying_a_sound_history_counts_exactly_what_it_holds() {
        let mut probe = Probe::new();
        probe.record(&Probe::edited());
        let audit = probe.store.verify();
        assert!(audit.is_clean(), "{:?}", audit.problems);
        assert_eq!(audit.records, 6);
        assert_eq!(audit.admissions, 6);
        assert_eq!(audit.revisions, 2);
        assert!(format!("{audit:?}").contains("StoreAudit"));
        assert_eq!(audit.clone(), audit);
    }

    /// A record's normalized identities are derived, never taken on trust: a
    /// forged claim would answer every later divergence comparison with a lie.
    #[test]
    fn verifying_detects_a_forged_derived_identity_claim() {
        let mut probe = Probe::new();
        let preserved = probe
            .store
            .content()
            .preserve(DigestDomain::DefinitionText, Probe::BASE.as_bytes())
            .unwrap();
        let id = RitualRevisionId::generate();
        let forged = RitualRevision::new(
            id,
            probe.grimoire,
            Ancestry::Unresolved,
            preserved.digest(),
            // The normalized identities of a *different* document, over these
            // bytes.
            normalized_domains(id, &identity(&Probe::edited())),
            normalization_schema(&identity(Probe::BASE)),
            authority(),
            None,
            None,
        )
        .unwrap();
        probe
            .store
            .admit(&HistoryRecord::RitualRevision(forged.clone()))
            .unwrap();

        assert_eq!(
            probe
                .store
                .check_derived_identity(&forged)
                .unwrap_err()
                .code(),
            "malformed_member_value"
        );
        let audit = probe.store.verify();
        assert!(!audit.is_clean());
        assert_eq!(audit.revisions, 1, "the sound revision still verifies");
        assert!(
            audit
                .problems
                .iter()
                .any(|problem| problem.location().ends_with(":normalized")),
            "the forged claim is located at the member that carried it"
        );
    }

    #[test]
    fn verifying_detects_a_definition_that_is_no_longer_itself() {
        let probe = Probe::new();
        let root = probe.store.history().revision(probe.root).unwrap().clone();
        let directory = probe.directory;
        // The registry holds an exclusive lock on its own file, so the substrate
        // has to be closed before it can be reopened over the damaged content.
        drop(probe.store);
        corrupt_object(
            directory.path(),
            Probe::BASE.as_bytes(),
            b"not the definition",
        );

        let reopened = LoreStore::open(directory.path()).unwrap();
        let audit = reopened.verify();
        assert!(!audit.is_clean());
        assert!(
            audit
                .problems
                .iter()
                .any(|problem| problem.code() == "content_digest_mismatch"),
            "{:?}",
            audit.problems
        );
        assert_eq!(
            reopened.definition_of(&root).unwrap_err().code(),
            "content_digest_mismatch"
        );
    }

    /// A crash between object install and index install leaves a durable,
    /// unindexed value; so does any older layout that never kept the index.
    /// Reopening is the recovery path, and it rebuilds rather than reports.
    #[test]
    fn opening_a_store_recovers_content_the_index_never_learned() {
        let Probe {
            directory, store, ..
        } = Probe::new();
        drop(store);
        {
            let content = ContentStore::new(
                LocalObjectStore::create(directory.path()).expect("reopens the object layout"),
            );
            content
                .preserve(DigestDomain::FileContent, b"durable but unindexed")
                .expect("preserves without any index attached");
        }

        let reopened = LoreStore::open(directory.path()).unwrap();
        let audit = reopened.verify();
        assert!(
            audit.is_clean(),
            "recovery rebuilt the index before the audit: {:?}",
            audit.problems
        );
    }

    /// An index entry the layout contradicts is not crash residue: recovery
    /// leaves it in place, and `verify` reports it as a metadata defect while
    /// the content itself keeps verifying under its own taxonomy.
    #[test]
    fn verify_reports_index_divergence_as_a_metadata_defect_not_content_damage() {
        let probe = Probe::new();
        let stale = giwri_store::ContentDescriptor::whole(ContentDigest::compute(
            DigestDomain::FileContent,
            b"never preserved here",
        ));
        probe
            .store
            .registry
            .content_index()
            .install(&stale)
            .expect("plants a stale lookup entry");

        let audit = probe.store.verify();
        assert!(!audit.is_clean());
        assert_eq!(audit.problems.len(), 1, "{:?}", audit.problems);
        let defect = &audit.problems[0];
        assert_eq!(defect.code(), "content_index_defect");
        assert_eq!(defect.location(), CONTENT_INDEX_LOCATION);
        assert!(defect.to_string().contains("stale entry"), "{defect}");
        assert!(
            audit.admissions > 0 && audit.revisions > 0,
            "every content and history walk still passed: {audit:?}"
        );

        // Reopening does not silently rewrite a contradicted claim either:
        // the defect is still there for the next audit to report.
        let directory = probe.directory;
        drop(probe.store);
        let reopened = LoreStore::open(directory.path()).unwrap();
        let audit = reopened.verify();
        assert_eq!(audit.problems.len(), 1, "{:?}", audit.problems);
        assert_eq!(audit.problems[0].code(), "content_index_defect");
    }

    /// Overwrites the stored object whose bytes are `original`.
    fn corrupt_object(project_root: &Path, original: &[u8], replacement: &[u8]) {
        let holding = stored_object(project_root, original)
            .expect("the object holding those bytes is stored somewhere");
        fs::write(holding, replacement).unwrap();
    }

    /// The stored object whose bytes are exactly `original`, if the store holds
    /// one.
    fn stored_object(project_root: &Path, original: &[u8]) -> Option<PathBuf> {
        let mut pending = vec![
            project_root
                .join(ENGINE_STATE_DIRECTORY)
                .join("store")
                .join("objects"),
        ];
        let mut found = None;
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(&directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else if fs::read(&path).unwrap() == original {
                    found = Some(path);
                }
            }
        }
        found
    }

    /// An observer that lets `keep` registry transactions finalize and stops
    /// every one after that.
    ///
    /// This is how the composed operations' partial states are reached
    /// deliberately rather than by waiting for a real crash: `track` and
    /// `record` are porcelain over several finalizations, and what they leave
    /// behind when the second one does not complete is a state the model calls
    /// valid.
    #[derive(Debug)]
    struct StopAfter {
        keep: usize,
        registry: bool,
        seen: std::sync::atomic::AtomicUsize,
    }

    impl StopAfter {
        /// Lets `keep` registry transactions finalize and stops the next.
        fn registry(keep: usize) -> giwri_store::DurabilityObservation {
            Self::observation(keep, true)
        }

        /// Lets `keep` physical insertions become durable and stops the next.
        fn objects(keep: usize) -> giwri_store::DurabilityObservation {
            Self::observation(keep, false)
        }

        fn observation(keep: usize, registry: bool) -> giwri_store::DurabilityObservation {
            giwri_store::DurabilityObservation::by(Arc::new(Self {
                keep,
                registry,
                seen: std::sync::atomic::AtomicUsize::new(0),
            }))
        }

        fn decide(&self) -> giwri_store::Continue {
            if self.seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < self.keep {
                giwri_store::Continue::Proceed
            } else {
                giwri_store::Continue::Abort
            }
        }
    }

    impl giwri_store::DurabilityObserver for StopAfter {
        fn reach(&self, point: giwri_store::FailPoint) -> giwri_store::Continue {
            if self.registry || point != giwri_store::FailPoint::BeforeDurabilityBarrier {
                return giwri_store::Continue::Proceed;
            }
            self.decide()
        }

        fn reach_registry(&self, point: giwri_store::RegistryFailPoint) -> giwri_store::Continue {
            if !self.registry || point != giwri_store::RegistryFailPoint::BeforeFinalizationBarrier
            {
                return giwri_store::Continue::Proceed;
            }
            self.decide()
        }
    }

    /// The Grimoire and its Root share a durability boundary; the continuation
    /// does not. A `track` interrupted after the atomic pair reports the
    /// Grimoire it really established rather than failing outright — the
    /// author still needs those identities to declare a binding.
    #[test]
    fn a_track_interrupted_after_the_atomic_pair_reports_what_it_established() {
        let directory = tempfile::TempDir::new().unwrap();
        let mut store = LoreStore::observed_by(directory.path(), StopAfter::registry(1)).unwrap();
        let registration = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .expect("the atomic Grimoire pair finalized");

        assert!(!registration.is_complete());
        assert!(registration.continuation.is_none());
        assert_eq!(
            registration
                .incomplete
                .as_ref()
                .expect("the refusal is reported, not swallowed")
                .code(),
            "transaction_interrupted"
        );
        assert!(
            store.history().grimoire(registration.grimoire).is_some()
                && store
                    .history()
                    .revision(registration.root_revision.id())
                    .is_some(),
            "the pair that did finalize is real history"
        );
        assert_eq!(
            store.history().bloodlines_of(registration.grimoire).len(),
            0,
            "nothing half-created a continuation"
        );
    }

    /// A `record` whose selection is interrupted keeps the revision. Refusing
    /// to select something has never made the authoring observation false.
    #[test]
    fn a_record_interrupted_after_the_revision_keeps_the_revision() {
        let directory = tempfile::TempDir::new().unwrap();
        // Let `track`'s three finalizations through, and the revision's, then
        // stop at the advance.
        let mut store = LoreStore::observed_by(directory.path(), StopAfter::registry(4)).unwrap();
        let registration = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .unwrap();
        assert!(registration.is_complete());
        let continuation = registration.continuation.clone().unwrap();
        let bound = BoundRitual {
            alias: "ci".to_owned(),
            grimoire: registration.grimoire,
            bloodline: continuation.bloodline,
        };

        let outcome = store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::edited(),
                &RecordIntent::ordinary(),
            )
            .expect("the revision itself was recorded");
        assert!(!outcome.is_complete());
        assert_eq!(
            outcome
                .advance
                .refusal()
                .expect("the interrupted selection is reported")
                .code(),
            "transaction_interrupted"
        );
        assert!(
            store.history().revision(outcome.revision.id()).is_some(),
            "the truthful authoring observation survives"
        );
        assert_eq!(
            scion(store.history(), bound.bloodline),
            Selection::Scion(registration.root_revision.id()),
            "an interrupted selection moved nothing"
        );
    }

    /// Naming the revision that is already selected is the ordinary case, not a
    /// stale one: it observes exactly the frontier that resolves to it.
    #[test]
    fn an_expectation_naming_the_current_scion_advances_ordinarily() {
        let mut probe = Probe::new();
        let bound = probe.bound();
        let outcome = probe
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::edited(),
                &RecordIntent {
                    expected: Some(probe.root),
                    ..RecordIntent::ordinary()
                },
            )
            .unwrap();
        assert!(outcome.is_complete());
        assert!(!outcome.advance.created_a_rival());
        assert_eq!(
            outcome.revision.ancestry().intrinsic_parents(),
            [probe.root]
        );
        assert_eq!(probe.scion(), Selection::Scion(outcome.revision.id()));
    }

    /// A Bloodline is a continuation *through one Grimoire*. A binding naming
    /// one Grimoire and another's Bloodline is incoherent, and saying so here
    /// is far clearer than letting it surface as a cross-Grimoire parentage
    /// refusal on the author's next edit.
    #[test]
    fn a_binding_naming_one_grimoire_and_another_continuation_is_incoherent() {
        let mut probe = Probe::new();
        let other = probe
            .store
            .track(&authority(), &name("other"), "o.toml", &Probe::edited())
            .unwrap();
        let elsewhere = other.continuation.clone().unwrap().bloodline;
        let error = probe
            .store
            .resolve(
                "ci",
                &RitualBinding {
                    default_bloodline: Some(elsewhere.as_record_id()),
                    ..probe.binding()
                },
            )
            .unwrap_err();
        assert_eq!(error.code(), "advance_target_outside_grimoire");
        assert_eq!(error.location(), "ci");
    }

    /// A revision the history does not hold cannot be built on, whichever way
    /// a caller arrived at its identity.
    #[test]
    fn a_scion_this_history_does_not_hold_is_named_exactly() {
        let probe = Probe::new();
        let stranger = RitualRevisionId::generate();
        let error = probe.store.require_revision(stranger).unwrap_err();
        assert_eq!(error.code(), "unknown_referent");
        assert_eq!(error.location(), stranger.to_string());
    }

    /// Bytes that verify under their digest but are not a document at all still
    /// have no identity to check.
    #[test]
    fn a_preserved_definition_that_is_not_text_has_no_identity_to_check() {
        let probe = Probe::new();
        let preserved = probe
            .store
            .content()
            .preserve(DigestDomain::DefinitionText, &[0xff, 0xfe])
            .unwrap();
        let id = RitualRevisionId::generate();
        let revision = RitualRevision::new(
            id,
            probe.grimoire,
            Ancestry::Unresolved,
            preserved.digest(),
            normalized_domains(id, &identity(Probe::BASE)),
            normalization_schema(&identity(Probe::BASE)),
            authority(),
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            probe
                .store
                .check_derived_identity(&revision)
                .unwrap_err()
                .code(),
            "unidentifiable_document"
        );
    }

    /// The normalization schema a record was taken under is a derived claim too,
    /// and this build can only vouch for the surface it normalizes.
    #[test]
    fn a_record_normalized_under_another_surface_version_is_not_vouched_for() {
        let probe = Probe::new();
        let preserved = probe
            .store
            .content()
            .preserve(DigestDomain::DefinitionText, Probe::BASE.as_bytes())
            .unwrap();
        let id = RitualRevisionId::generate();
        let revision = RitualRevision::new(
            id,
            probe.grimoire,
            Ancestry::Unresolved,
            preserved.digest(),
            normalized_domains(id, &identity(Probe::BASE)),
            SchemaVersion::new("9.9.9").unwrap(),
            authority(),
            None,
            None,
        )
        .unwrap();
        let error = probe.store.check_derived_identity(&revision).unwrap_err();
        assert_eq!(error.code(), "unsupported_normalization_schema");
        assert!(error.location().ends_with(":normalization_schema"));
    }

    /// Every durability boundary the composed operations cross leaves a
    /// truthful state.
    ///
    /// `track` is three finalizations over two preserves-then-records, and each
    /// prefix of it is a state the model calls valid. Walking the boundaries
    /// rather than testing one of them is what establishes that no stage leaves
    /// the in-memory history claiming something the registry never admitted.
    #[test]
    fn every_stage_of_a_composed_track_leaves_a_truthful_state() {
        // Stopping the very first transaction stops the atomic pair, so there
        // is no Grimoire at all — not a Grimoire with no root.
        let directory = tempfile::TempDir::new().unwrap();
        let mut store = LoreStore::observed_by(directory.path(), StopAfter::registry(0)).unwrap();
        let refused = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .expect_err("the atomic pair did not finalize");
        assert_eq!(refused.code(), "transaction_interrupted");
        assert!(
            store.history().is_empty(),
            "an abandoned atomic pair leaves neither of its two records"
        );

        // Stopping the third leaves the Grimoire, its Root, and a Bloodline
        // that has selected nothing — which is a complete, valid history.
        let directory = tempfile::TempDir::new().unwrap();
        let mut store = LoreStore::observed_by(directory.path(), StopAfter::registry(2)).unwrap();
        let registration = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .expect("the pair and the Bloodline finalized");
        assert!(!registration.is_complete());
        assert!(registration.continuation.is_none());
        assert_eq!(
            store.history().bloodlines_of(registration.grimoire).len(),
            1,
            "the Bloodline that did finalize is real"
        );
        let bloodline = store.history().bloodlines_of(registration.grimoire)[0].id();
        assert_eq!(
            scion(store.history(), bloodline),
            Selection::Unselected,
            "a Bloodline may validly exist before any selection"
        );
    }

    /// A `record` whose *revision* could not be preserved records nothing, and
    /// never reaches the selection half at all.
    #[test]
    fn a_record_whose_revision_could_not_be_recorded_selects_nothing() {
        let directory = tempfile::TempDir::new().unwrap();
        let mut store = LoreStore::observed_by(directory.path(), StopAfter::registry(3)).unwrap();
        let registration = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .unwrap();
        let continuation = registration.continuation.clone().unwrap();
        let bound = BoundRitual {
            alias: "ci".to_owned(),
            grimoire: registration.grimoire,
            bloodline: continuation.bloodline,
        };
        let held = store.history().len();

        let refused = store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                &Probe::edited(),
                &RecordIntent::ordinary(),
            )
            .expect_err("the revision's own transaction was stopped");
        assert_eq!(refused.code(), "transaction_interrupted");
        assert_eq!(store.history().len(), held, "nothing was recorded");
        assert_eq!(
            scion(store.history(), bound.bloodline),
            Selection::Scion(registration.root_revision.id())
        );
    }

    /// Preserve comes before Record, so a definition that cannot be preserved
    /// stops the operation before any identity could name it.
    #[test]
    fn a_definition_that_cannot_be_preserved_records_nothing() {
        let directory = tempfile::TempDir::new().unwrap();
        let mut store = LoreStore::observed_by(directory.path(), StopAfter::objects(0)).unwrap();
        let refused = store
            .track(&authority(), &name("ci"), "ci.toml", Probe::BASE)
            .expect_err("the definition could not be preserved");
        assert_eq!(refused.code(), "durability_interrupted");
        assert!(store.history().is_empty());
    }

    #[test]
    fn the_public_surface_compares_clones_and_renders() {
        assert_eq!(
            IdenticalContentPolicy::Refuse,
            IdenticalContentPolicy::Refuse
        );
        assert_ne!(
            IdenticalContentPolicy::Refuse,
            IdenticalContentPolicy::Record
        );
        assert_ne!(RivalPolicy::Refuse, RivalPolicy::Accept);
        assert!(format!("{:?}", RivalPolicy::Accept).contains("Accept"));
        let plan = ImportPlan::EstablishNewRoot { name: name("x") };
        assert_eq!(plan.clone(), plan);
        assert_ne!(plan, ImportPlan::PreserveApocryphal);
        assert!(format!("{plan:?}").contains("EstablishNewRoot"));
        let continuation = Continuation {
            bloodline: BloodlineId::generate(),
            advance: BloodlineAdvanceId::generate(),
        };
        assert_eq!(continuation.clone(), continuation);
        assert!(format!("{continuation:?}").contains("Continuation"));
        assert!(StoreAudit::default().is_clean());
    }
}
