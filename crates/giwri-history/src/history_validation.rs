//! The one trusted path between the store and the history domain.
//!
//! Everything that establishes whether a history record may be believed goes
//! through [`HistoryClosure::absorb`]. Ordinary reads reach it through
//! [`load_history`], authoring reaches it through [`record_observation`] and
//! [`establish_grimoire`], and exhaustive verification reaches it through
//! [`verify_history`]. There is no second validator, no second decoder, and no
//! second identity rule anywhere in this crate, which is what makes a forged
//! cross-Grimoire parent fail closed identically whichever door it arrived
//! through.
//!
//! # Two bands of invariant, deliberately separated
//!
//! `history-authority-record-shape-sketch.md` §16.13 settles that direct
//! authoring invariants are *local* invariants:
//!
//! > normal authoring commands should reject operations they can already prove
//! > would violate ancestry, naming, or selection rules. This does not imply
//! > decentralized merge can prevent all conflicting authority from being
//! > represented later.
//!
//! [`HistoryClosure::absorb`] therefore enforces only what must be true of any
//! history, however it converged: intra-Grimoire ancestry, root singularity,
//! tether subjects, acyclicity, frontier canonicality, and frontier-relative
//! selection monotonicity. The genuinely local rules —
//! [`HistoryClosure::check_bloodline_creation`] and
//! [`HistoryClosure::check_advance`] — are separate calls an authoring command
//! makes *before* recording. A same-name Bloodline and a stale-frontier advance
//! are writes a local command refuses and a converged history must still be able
//! to hold; collapsing the two bands would make GIWRI unable to represent the
//! divergence it exists to preserve.
//!
//! # Atomicity
//!
//! Each primitive authority observation is individually atomic. Grimoire
//! creation is the one deliberate exception (§13, §16.6): the Grimoire record
//! and its first `RitualRevision{Root}` finalize in one registry transaction, so
//! ordinary creation can never leave a finalized rootless Grimoire. They remain
//! two distinct semantic records; only their durability boundary is shared.
//!
//! Everything else composes as porcelain, and truthful partial completion is a
//! valid state rather than corruption: a revision with no advance, a tether with
//! no advance, and a Bloodline with no selection are all complete histories.

use crate::advance::BloodlineAdvance;
use crate::bloodline::Bloodline;
use crate::derivation::GrimoireDerivation;
use crate::grimoire::Grimoire;
use crate::history_error::{HistoryError, HistoryErrorKind, HistoryResult};
use crate::history_query::{advance_frontier, descends_from, tethered};
use crate::record_body::{
    BloodlineAdvanceId, BloodlineId, GrimoireDerivationId, GrimoireId, HistoryIdentity,
    RitualRevisionId, TetherResolutionId,
};
use crate::ritual_revision::{Ancestry, RitualRevision};
use crate::tether::TetherResolution;
use giwri_domain::{DigestDomain, RecordId, RecordKind};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, Preserved, RecordRegistry, RecordTransaction,
    RegisteredRecord, StoreError, VerificationReport, verify,
};
use std::collections::BTreeMap;
use std::fmt;

/// One record of the history authority family, whichever family it belongs to.
///
/// The union exists so absorption, preservation, and admission are written once
/// rather than six times. It carries no state of its own: every method
/// dispatches straight to the family's own implementation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "the frozen RitualRevision shape is genuinely the widest record; boxing it would put an indirection on the hottest family this crate reads, to save stack on a value that never lives in a long-lived collection"
)]
pub enum HistoryRecord {
    Grimoire(Grimoire),
    RitualRevision(RitualRevision),
    TetherResolution(TetherResolution),
    Bloodline(Bloodline),
    BloodlineAdvance(BloodlineAdvance),
    GrimoireDerivation(GrimoireDerivation),
}

impl HistoryRecord {
    /// The record families this crate implements.
    pub const KINDS: [RecordKind; 6] = [
        RecordKind::Grimoire,
        RecordKind::RitualRevision,
        RecordKind::TetherResolution,
        RecordKind::Bloodline,
        RecordKind::BloodlineAdvance,
        RecordKind::GrimoireDerivation,
    ];

    /// The durable identity of this historical fact.
    #[must_use]
    pub fn id(&self) -> RecordId {
        match self {
            Self::Grimoire(record) => record.id().as_record_id(),
            Self::RitualRevision(record) => record.id().as_record_id(),
            Self::TetherResolution(record) => record.id().as_record_id(),
            Self::Bloodline(record) => record.id().as_record_id(),
            Self::BloodlineAdvance(record) => record.id().as_record_id(),
            Self::GrimoireDerivation(record) => record.id().as_record_id(),
        }
    }

    /// The identity domain this family's canonical bodies are digested in.
    #[must_use]
    pub const fn digest_domain(&self) -> DigestDomain {
        match self {
            Self::Grimoire(_) => Grimoire::DOMAIN,
            Self::RitualRevision(_) => RitualRevision::DOMAIN,
            Self::TetherResolution(_) => TetherResolution::DOMAIN,
            Self::Bloodline(_) => Bloodline::DOMAIN,
            Self::BloodlineAdvance(_) => BloodlineAdvance::DOMAIN,
            Self::GrimoireDerivation(_) => GrimoireDerivation::DOMAIN,
        }
    }

    /// The canonical RFC 8785 bytes of this record body.
    ///
    /// # Errors
    ///
    /// Returns a rejection when the record cannot be canonically encoded.
    pub fn to_canonical_bytes(&self) -> HistoryResult<Vec<u8>> {
        match self {
            Self::Grimoire(record) => record.to_canonical_bytes(),
            Self::RitualRevision(record) => record.to_canonical_bytes(),
            Self::TetherResolution(record) => record.to_canonical_bytes(),
            Self::Bloodline(record) => record.to_canonical_bytes(),
            Self::BloodlineAdvance(record) => record.to_canonical_bytes(),
            Self::GrimoireDerivation(record) => record.to_canonical_bytes(),
        }
    }

    /// Reads the record body `id` names.
    ///
    /// The admitted identity chooses the family, and the body carries its own
    /// identity, so a registry association that names one record with another's
    /// bytes is caught here rather than believed.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::NotAHistoryRecord`] when `id` names a family
    /// outside this set, [`HistoryErrorKind::DivergentRecordBody`] when the body
    /// carries a different identity than the one admitted, and the family's own
    /// rejection when the bytes are not one canonical body.
    pub fn decode(id: RecordId, bytes: &[u8]) -> HistoryResult<Self> {
        let location = id.to_string();
        let record = match id.kind() {
            RecordKind::Grimoire => Self::Grimoire(Grimoire::decode(&location, bytes)?),
            RecordKind::RitualRevision => {
                Self::RitualRevision(RitualRevision::decode(&location, bytes)?)
            }
            RecordKind::TetherResolution => {
                Self::TetherResolution(TetherResolution::decode(&location, bytes)?)
            }
            RecordKind::Bloodline => Self::Bloodline(Bloodline::decode(&location, bytes)?),
            RecordKind::BloodlineAdvance => {
                Self::BloodlineAdvance(BloodlineAdvance::decode(&location, bytes)?)
            }
            RecordKind::GrimoireDerivation => {
                Self::GrimoireDerivation(GrimoireDerivation::decode(&location, bytes)?)
            }
            other => {
                return Err(HistoryError::new(
                    location,
                    HistoryErrorKind::NotAHistoryRecord(other),
                ));
            }
        };
        if record.id() == id {
            Ok(record)
        } else {
            Err(HistoryError::new(
                location,
                HistoryErrorKind::DivergentRecordBody(record.id()),
            ))
        }
    }
}

macro_rules! history_record_from {
    ($type:ty, $variant:ident) => {
        impl From<$type> for HistoryRecord {
            fn from(record: $type) -> Self {
                Self::$variant(record)
            }
        }
    };
}

history_record_from!(Grimoire, Grimoire);
history_record_from!(RitualRevision, RitualRevision);
history_record_from!(TetherResolution, TetherResolution);
history_record_from!(Bloodline, Bloodline);
history_record_from!(BloodlineAdvance, BloodlineAdvance);
history_record_from!(GrimoireDerivation, GrimoireDerivation);

/// Everything one history knows, and the only place it is checked.
///
/// The maps are the authority. `tethers_by_subject` beside them is a rebuildable
/// index over the same absorbed records — an optimisation, never a second
/// statement of what is true.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryClosure {
    grimoires: BTreeMap<GrimoireId, Grimoire>,
    revisions: BTreeMap<RitualRevisionId, RitualRevision>,
    tethers: BTreeMap<TetherResolutionId, TetherResolution>,
    bloodlines: BTreeMap<BloodlineId, Bloodline>,
    advances: BTreeMap<BloodlineAdvanceId, BloodlineAdvance>,
    derivations: BTreeMap<GrimoireDerivationId, GrimoireDerivation>,
    tethers_by_subject: BTreeMap<RitualRevisionId, Vec<TetherResolutionId>>,
}

impl HistoryClosure {
    /// A history that knows nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many records this history holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.grimoires.len()
            + self.revisions.len()
            + self.tethers.len()
            + self.bloodlines.len()
            + self.advances.len()
            + self.derivations.len()
    }

    /// Whether this history holds nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[must_use]
    pub fn grimoire(&self, id: GrimoireId) -> Option<&Grimoire> {
        self.grimoires.get(&id)
    }

    #[must_use]
    pub fn revision(&self, id: RitualRevisionId) -> Option<&RitualRevision> {
        self.revisions.get(&id)
    }

    #[must_use]
    pub fn tether(&self, id: TetherResolutionId) -> Option<&TetherResolution> {
        self.tethers.get(&id)
    }

    #[must_use]
    pub fn bloodline(&self, id: BloodlineId) -> Option<&Bloodline> {
        self.bloodlines.get(&id)
    }

    #[must_use]
    pub fn advance(&self, id: BloodlineAdvanceId) -> Option<&BloodlineAdvance> {
        self.advances.get(&id)
    }

    #[must_use]
    pub fn derivation(&self, id: GrimoireDerivationId) -> Option<&GrimoireDerivation> {
        self.derivations.get(&id)
    }

    /// Every cross-Grimoire derivation naming `revision` as its source or
    /// destination, in canonical identity order.
    ///
    /// The result is a derived inspection view over the admitted derivation
    /// records. Its ordering is for determinism only and does not imply
    /// chronology or direction beyond each record's typed endpoints.
    #[must_use]
    pub fn derivations_touching_revision(
        &self,
        revision: RitualRevisionId,
    ) -> Vec<&GrimoireDerivation> {
        self.derivations
            .values()
            .filter(|derivation| {
                derivation.source_revision() == revision
                    || derivation.destination_root() == revision
            })
            .collect()
    }

    /// Every tether asserting ancestry for one revision, in identity order.
    #[must_use]
    pub fn tethers_of(&self, subject: RitualRevisionId) -> Vec<&TetherResolution> {
        self.tethers_by_subject
            .get(&subject)
            .map(|ids| ids.iter().filter_map(|id| self.tethers.get(id)).collect())
            .unwrap_or_default()
    }

    /// Every revision this history holds, in identity order.
    ///
    /// Revision identity is Grimoire-independent, so a caller asking "where else
    /// have these exact bytes been observed?" asks across every Grimoire at
    /// once — content correspondence is not a Grimoire-scoped question.
    pub fn revisions(&self) -> impl Iterator<Item = &RitualRevision> {
        self.revisions.values()
    }

    /// Every revision of one Grimoire, in identity order.
    #[must_use]
    pub fn revisions_of(&self, grimoire: GrimoireId) -> Vec<&RitualRevision> {
        self.revisions
            .values()
            .filter(|revision| revision.grimoire() == grimoire)
            .collect()
    }

    /// Every Bloodline of one Grimoire, in identity order.
    #[must_use]
    pub fn bloodlines_of(&self, grimoire: GrimoireId) -> Vec<&Bloodline> {
        self.bloodlines
            .values()
            .filter(|bloodline| bloodline.grimoire() == grimoire)
            .collect()
    }

    /// Every advance of one Bloodline, in identity order.
    #[must_use]
    pub fn advances_of(&self, bloodline: BloodlineId) -> Vec<&BloodlineAdvance> {
        self.advances
            .values()
            .filter(|advance| advance.bloodline() == bloodline)
            .collect()
    }

    /// Whether this history already holds `id` with exactly this body.
    ///
    /// Absent is `false`; held with exactly this body is `true`; held with a
    /// different body is the integrity failure, because one identity naming two
    /// bodies is never ordinary convergence.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::DivergentRecordBody`].
    pub fn converges(&self, record: &HistoryRecord) -> HistoryResult<bool> {
        let existing = match record {
            HistoryRecord::Grimoire(new) => self.grimoires.get(&new.id()).map(|held| held == new),
            HistoryRecord::RitualRevision(new) => {
                self.revisions.get(&new.id()).map(|held| held == new)
            }
            HistoryRecord::TetherResolution(new) => {
                self.tethers.get(&new.id()).map(|held| held == new)
            }
            HistoryRecord::Bloodline(new) => self.bloodlines.get(&new.id()).map(|held| held == new),
            HistoryRecord::BloodlineAdvance(new) => {
                self.advances.get(&new.id()).map(|held| held == new)
            }
            HistoryRecord::GrimoireDerivation(new) => {
                self.derivations.get(&new.id()).map(|held| held == new)
            }
        };
        match existing {
            None => Ok(false),
            Some(true) => Ok(true),
            Some(false) => Err(HistoryError::new(
                record.id().to_string(),
                HistoryErrorKind::DivergentRecordBody(record.id()),
            )),
        }
    }

    fn refuse(record: &HistoryRecord, kind: HistoryErrorKind) -> HistoryError {
        HistoryError::new(record.id().to_string(), kind)
    }

    fn require_grimoire(
        &self,
        record: &HistoryRecord,
        grimoire: GrimoireId,
    ) -> HistoryResult<&Grimoire> {
        self.grimoires.get(&grimoire).ok_or_else(|| {
            Self::refuse(
                record,
                HistoryErrorKind::UnknownReferent(grimoire.as_record_id()),
            )
        })
    }

    fn require_revision(
        &self,
        record: &HistoryRecord,
        revision: RitualRevisionId,
    ) -> HistoryResult<&RitualRevision> {
        self.revisions.get(&revision).ok_or_else(|| {
            Self::refuse(
                record,
                HistoryErrorKind::UnknownReferent(revision.as_record_id()),
            )
        })
    }

    /// Checks that every asserted parent of `subject` is a revision of the same
    /// Grimoire, and that asserting them would not make the subject its own
    /// ancestor.
    ///
    /// This is the single implementation of the intra-Grimoire ancestry law. A
    /// revision's intrinsic parents and a tether's asserted parents both arrive
    /// here, so a forged cross-Grimoire edge cannot enter through the quieter of
    /// the two doors.
    fn check_asserted_parents(
        &self,
        record: &HistoryRecord,
        grimoire: GrimoireId,
        subject: Option<RitualRevisionId>,
        parents: &[RitualRevisionId],
    ) -> HistoryResult<()> {
        for parent in parents {
            let held = self.require_revision(record, *parent)?;
            if held.grimoire() != grimoire {
                return Err(Self::refuse(record, HistoryErrorKind::CrossGrimoireParent));
            }
            if let Some(subject) = subject
                && (*parent == subject || descends_from(self, *parent, subject))
            {
                return Err(Self::refuse(record, HistoryErrorKind::AncestryCycle));
            }
        }
        Ok(())
    }

    /// Absorbs one record into this history, or refuses it.
    ///
    /// Re-absorbing an identity with exactly the same body is ordinary
    /// decentralized convergence and succeeds without changing anything.
    /// Absorbing it with a different body is an integrity failure that changes
    /// nothing.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::UnknownReferent`] when a record names a
    /// record this history does not hold — deferrable while a closure is still
    /// being assembled — and the specific closure invariant otherwise.
    pub fn absorb(&mut self, record: HistoryRecord) -> HistoryResult<()> {
        if self.converges(&record)? {
            return Ok(());
        }
        match record {
            HistoryRecord::Grimoire(grimoire) => {
                self.grimoires.insert(grimoire.id(), grimoire);
            }
            HistoryRecord::RitualRevision(revision) => {
                let held = HistoryRecord::RitualRevision(revision.clone());
                self.require_grimoire(&held, revision.grimoire())?;
                match revision.ancestry() {
                    Ancestry::Root => {
                        if self
                            .revisions_of(revision.grimoire())
                            .iter()
                            .any(|other| other.is_root())
                        {
                            return Err(Self::refuse(
                                &held,
                                HistoryErrorKind::MultipleGrimoireRoots,
                            ));
                        }
                    }
                    Ancestry::Parents(parents) => self.check_asserted_parents(
                        &held,
                        revision.grimoire(),
                        None,
                        parents.as_slice(),
                    )?,
                    Ancestry::Unresolved => {}
                }
                self.revisions.insert(revision.id(), revision);
            }
            HistoryRecord::TetherResolution(tether) => {
                let held = HistoryRecord::TetherResolution(tether.clone());
                let subject = self.require_revision(&held, tether.subject())?;
                if !matches!(subject.ancestry(), Ancestry::Unresolved) {
                    return Err(Self::refuse(
                        &held,
                        HistoryErrorKind::TetherSubjectNotUnresolved,
                    ));
                }
                let grimoire = subject.grimoire();
                self.check_asserted_parents(
                    &held,
                    grimoire,
                    Some(tether.subject()),
                    tether.parents(),
                )?;
                self.tethers_by_subject
                    .entry(tether.subject())
                    .or_default()
                    .push(tether.id());
                self.tethers.insert(tether.id(), tether);
            }
            HistoryRecord::Bloodline(bloodline) => {
                let held = HistoryRecord::Bloodline(bloodline.clone());
                self.require_grimoire(&held, bloodline.grimoire())?;
                self.bloodlines.insert(bloodline.id(), bloodline);
            }
            HistoryRecord::BloodlineAdvance(advance) => {
                self.absorb_advance(advance)?;
            }
            HistoryRecord::GrimoireDerivation(derivation) => {
                let held = HistoryRecord::GrimoireDerivation(derivation.clone());
                let source = self
                    .require_revision(&held, derivation.source_revision())?
                    .grimoire();
                let destination = self.require_revision(&held, derivation.destination_root())?;
                if destination.grimoire() == source {
                    return Err(Self::refuse(
                        &held,
                        HistoryErrorKind::DerivationWithinOneGrimoire,
                    ));
                }
                if !destination.is_root() {
                    return Err(Self::refuse(
                        &held,
                        HistoryErrorKind::DerivationDestinationNotRoot,
                    ));
                }
                self.derivations.insert(derivation.id(), derivation);
            }
        }
        Ok(())
    }

    fn absorb_advance(&mut self, advance: BloodlineAdvance) -> HistoryResult<()> {
        let held = HistoryRecord::BloodlineAdvance(advance.clone());
        let bloodline = self
            .bloodlines
            .get(&advance.bloodline())
            .ok_or_else(|| {
                Self::refuse(
                    &held,
                    HistoryErrorKind::UnknownReferent(advance.bloodline().as_record_id()),
                )
            })?
            .grimoire();
        let target = self.require_revision(&held, advance.target())?;
        if target.grimoire() != bloodline {
            return Err(Self::refuse(
                &held,
                HistoryErrorKind::AdvanceTargetOutsideGrimoire,
            ));
        }
        if !tethered(self, advance.target()) {
            return Err(Self::refuse(
                &held,
                HistoryErrorKind::AdvanceTargetUntethered,
            ));
        }

        let mut observed_targets = Vec::new();
        for observed in advance.observed_frontier().as_slice() {
            let earlier = self.advances.get(observed).ok_or_else(|| {
                Self::refuse(
                    &held,
                    HistoryErrorKind::UnknownReferent(observed.as_record_id()),
                )
            })?;
            if earlier.bloodline() != advance.bloodline() {
                return Err(Self::refuse(
                    &held,
                    HistoryErrorKind::ForeignFrontierAdvance,
                ));
            }
            observed_targets.push(earlier.target());
        }

        // Ordinary advancement is ancestry-monotonic *relative to the frontier
        // it observed*: the selection either restates one of that frontier's
        // targets or continues from one of them. Whether the observed frontier
        // was the Bloodline's whole current frontier is a separate, local
        // question — see `check_advance` — because a stale observed frontier is
        // exactly how legitimate rival Scion claimants arise.
        if !observed_targets.is_empty()
            && !observed_targets.iter().any(|observed| {
                *observed == advance.target() || descends_from(self, advance.target(), *observed)
            })
        {
            return Err(Self::refuse(&held, HistoryErrorKind::NonMonotonicAdvance));
        }

        self.advances.insert(advance.id(), advance);
        Ok(())
    }

    /// Assembles a history from records in any order.
    ///
    /// Records whose referents have not been absorbed yet are deferred and
    /// retried, so an enumeration that arrives in registry order rather than
    /// dependency order still meets exactly the same validation. Every other
    /// rejection stops the assembly immediately, and a set of records that can
    /// never resolve — mutually referential parentage, for instance — fails
    /// closed with the referent it was still waiting for.
    ///
    /// # Errors
    ///
    /// Returns the first closure invariant any record violates.
    pub fn assemble(records: Vec<HistoryRecord>) -> HistoryResult<Self> {
        let (closure, mut faults) = Self::settle(records, false);
        match faults.pop() {
            None => Ok(closure),
            Some(fault) => Err(fault),
        }
    }

    /// The one assembly loop behind both doors.
    ///
    /// Fail-fast (`exhaustive == false`) stops at the first non-deferrable
    /// rejection, which is what an ordinary read must do: nothing after a
    /// fault may be believed. Exhaustive assembly records the fault, skips
    /// that record, and continues, so one verification walk reports every
    /// independent fault a damaged history holds rather than one per repair
    /// attempt. A round that stalls — records still waiting on referents
    /// nothing will supply — reports each remaining record's own deferral in
    /// input order, so the outcome is deterministic through either door.
    fn settle(records: Vec<HistoryRecord>, exhaustive: bool) -> (Self, Vec<HistoryError>) {
        let mut closure = Self::new();
        let mut faults = Vec::new();
        let mut pending = records;
        loop {
            let mut deferred: Vec<(HistoryRecord, HistoryError)> = Vec::new();
            let mut absorbed_any = false;
            for record in pending {
                match closure.absorb(record.clone()) {
                    Ok(()) => absorbed_any = true,
                    Err(fault) if matches!(fault.kind(), HistoryErrorKind::UnknownReferent(_)) => {
                        deferred.push((record, fault));
                    }
                    Err(fault) => {
                        faults.push(fault);
                        if !exhaustive {
                            return (closure, faults);
                        }
                    }
                }
            }
            if deferred.is_empty() {
                return (closure, faults);
            }
            if !absorbed_any {
                if exhaustive {
                    faults.extend(deferred.into_iter().map(|(_, fault)| fault));
                } else {
                    faults.push(deferred.swap_remove(0).1);
                }
                return (closure, faults);
            }
            pending = deferred.into_iter().map(|(record, _)| record).collect();
        }
    }

    /// The local rule an authoring command applies before creating a Bloodline.
    ///
    /// Normal direct authoring rejects a second Bloodline with the same name in
    /// one Grimoire. This is not global identity: two disconnected replicas may
    /// still create same-name Bloodlines, and [`Self::absorb`] accepts the
    /// collision so the ambiguity is preserved and surfaced rather than resolved
    /// by arrival order.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::DuplicateBloodlineName`].
    pub fn check_bloodline_creation(&self, bloodline: &Bloodline) -> HistoryResult<()> {
        if self
            .bloodlines_of(bloodline.grimoire())
            .iter()
            .any(|held| held.name() == bloodline.name() && held.id() != bloodline.id())
        {
            return Err(HistoryError::new(
                bloodline.id().to_string(),
                HistoryErrorKind::DuplicateBloodlineName(bloodline.name().to_string()),
            ));
        }
        Ok(())
    }

    /// The local rule an authoring command applies before recording an advance.
    ///
    /// An ordinary advance must observe exactly the Bloodline's current frontier
    /// as this replica knows it, so a known divergent frontier cannot be
    /// silently collapsed by a single-frontier advance and a known stale
    /// frontier cannot create a rival claimant without the operator being told.
    /// [`Self::absorb`] does not apply this rule: a converged history legitimately
    /// contains advances recorded against frontiers their authors could not have
    /// known were stale.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::StaleObservedFrontier`].
    pub fn check_advance(&self, advance: &BloodlineAdvance) -> HistoryResult<()> {
        let current = advance_frontier(self, advance.bloodline());
        if current == advance.observed_frontier().as_slice() {
            Ok(())
        } else {
            Err(HistoryError::new(
                advance.id().to_string(),
                HistoryErrorKind::StaleObservedFrontier,
            ))
        }
    }
}

/// A failure of one composed history operation: the store's, or the domain's.
///
/// Both taxonomies survive rather than being flattened into one string, because
/// "the disk could not answer" and "this history would be false" are different
/// answers that call for different responses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryOperationError {
    Storage(StoreError),
    History(HistoryError),
}

impl fmt::Display for HistoryOperationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => error.fmt(f),
            Self::History(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for HistoryOperationError {}

impl From<StoreError> for HistoryOperationError {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

impl From<HistoryError> for HistoryOperationError {
    fn from(error: HistoryError) -> Self {
        Self::History(error)
    }
}

/// The outcome of one composed history operation.
pub type OperationResult<T> = Result<T, HistoryOperationError>;

/// Preserves one record body, returning the token admission requires.
///
/// # Errors
///
/// Returns the encoding rejection, or the storage failure that prevented the
/// body from becoming durable.
pub fn preserve_record<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    record: &HistoryRecord,
) -> OperationResult<Preserved> {
    let bytes = record.to_canonical_bytes()?;
    Ok(content.preserve(record.digest_domain(), &bytes)?)
}

/// Records one independently meaningful history observation.
///
/// Each primitive is individually atomic. If a composite porcelain operation
/// fails after this one finalized, the record it finalized remains truthful
/// history: a revision with no later advance, a tether with no post-tether
/// advance, and a newly created Bloodline with no selection are valid states, not
/// corruption.
///
/// # Errors
///
/// Returns the domain rejection when `record` would contradict `history`, or the
/// storage failure that prevented the observation from becoming durable. On any
/// failure `history` is left untouched: an in-memory history that claimed a
/// record the registry never admitted would validate the *next* operation
/// against something that is not there.
pub fn record_observation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    history: &mut HistoryClosure,
    record: &HistoryRecord,
) -> OperationResult<Finalized>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut proposed = history.clone();
    proposed.absorb(record.clone())?;
    let body = preserve_record(content, record)?;
    let mut transaction = registry.begin()?;
    transaction.admit(record.id(), body)?;
    let finalized = transaction.finalize()?;
    *history = proposed;
    Ok(finalized)
}

/// Establishes a Grimoire and its initial Root revision in one transaction.
///
/// This is the one atomic multi-record group in the history model. They remain
/// two distinct semantic records; what they share is a durability boundary, so
/// ordinary creation can never finalize a Grimoire with no usable root because a
/// command died between two writes. An abandoned transaction leaves neither.
///
/// # Errors
///
/// Returns [`HistoryErrorKind::EstablishmentRevisionNotOwnRoot`] when the
/// revision's ancestry is not the affirmative `Root` or the revision names a
/// different Grimoire than the one being established, the domain rejection when
/// either record would contradict `history`, or the storage failure that
/// prevented the group from becoming durable. On any failure `history` is left
/// untouched.
pub fn establish_grimoire<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    history: &mut HistoryClosure,
    grimoire: Grimoire,
    root: RitualRevision,
) -> OperationResult<Finalized>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    // The relational half of the promise above: absorption alone would accept
    // an Unresolved first revision, or a Root of some other Grimoire this
    // history already holds, and either would finalize a Grimoire with no
    // usable root of its own.
    if !matches!(root.ancestry(), Ancestry::Root) || root.grimoire() != grimoire.id() {
        return Err(HistoryError::new(
            root.id().to_string(),
            HistoryErrorKind::EstablishmentRevisionNotOwnRoot,
        )
        .into());
    }
    let mut proposed = history.clone();
    let grimoire = HistoryRecord::Grimoire(grimoire);
    let root = HistoryRecord::RitualRevision(root);
    proposed.absorb(grimoire.clone())?;
    proposed.absorb(root.clone())?;

    let grimoire_body = preserve_record(content, &grimoire)?;
    let root_body = preserve_record(content, &root)?;
    let mut transaction = registry.begin()?;
    transaction.admit(grimoire.id(), grimoire_body)?;
    transaction.admit(root.id(), root_body)?;
    let finalized = transaction.finalize()?;
    *history = proposed;
    Ok(finalized)
}

/// Reads every history record the registry has admitted.
///
/// This is the ordinary read path, and it is the same three primitives
/// verification uses: enumerate admissions, load each body through the one
/// trusted content read, decode it through the one decoder, and absorb it
/// through the one validator.
///
/// # Errors
///
/// Returns the first domain rejection, or the storage failure that stopped the
/// read.
pub fn load_history<P, R>(
    content: &ContentStore<P>,
    registry: &R,
) -> OperationResult<HistoryClosure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    Ok(HistoryClosure::assemble(read_records(content, registry)?)?)
}

/// The one trusted read of a single admission: load the body through the one
/// content read, decode it through the one decoder, and require the admission
/// digest's domain to be the domain the record's own family digests its
/// canonical bodies in — the same [`HistoryRecord::digest_domain`] the write
/// path preserves under.
///
/// The content store already verifies the bytes against the digest that names
/// them; without the domain comparison an out-of-band admission could name a
/// perfectly sound body under a foreign identity domain and still be believed.
fn read_record<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    admission: &RegisteredRecord,
) -> OperationResult<HistoryRecord> {
    let bytes = content.load(&admission.digest())?;
    let record = HistoryRecord::decode(admission.id(), &bytes)?;
    let expected = record.digest_domain();
    let found = admission.digest().domain();
    if found == expected {
        Ok(record)
    } else {
        Err(HistoryError::new(
            admission.id().to_string(),
            HistoryErrorKind::DigestDomainMismatch { expected, found },
        )
        .into())
    }
}

fn read_records<P, R>(
    content: &ContentStore<P>,
    registry: &R,
) -> OperationResult<Vec<HistoryRecord>>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut records = Vec::new();
    for kind in HistoryRecord::KINDS {
        for admission in registry.enumerate(Some(kind))? {
            records.push(read_record(content, &admission)?);
        }
    }
    Ok(records)
}

/// The verification walk's variant of [`read_records`]: the same shared read
/// for each admission, but a domain rejection becomes a finding rather than
/// the end of the walk. A storage failure still ends it, because that half is
/// already the substrate walk's finding.
fn read_records_exhaustively<P, R>(
    content: &ContentStore<P>,
    registry: &R,
) -> Result<(Vec<HistoryRecord>, Vec<HistoryError>), StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut records = Vec::new();
    let mut findings = Vec::new();
    for kind in HistoryRecord::KINDS {
        for admission in registry.enumerate(Some(kind))? {
            match read_record(content, &admission) {
                Ok(record) => records.push(record),
                Err(HistoryOperationError::History(fault)) => findings.push(fault),
                Err(HistoryOperationError::Storage(fault)) => return Err(fault),
            }
        }
    }
    Ok((records, findings))
}

/// What one exhaustive walk of a reopened history found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryVerificationReport {
    substrate: VerificationReport,
    findings: Vec<HistoryError>,
    records_decoded: usize,
}

impl HistoryVerificationReport {
    /// What the storage substrate's own exhaustive walk found.
    #[must_use]
    pub const fn substrate(&self) -> &VerificationReport {
        &self.substrate
    }

    /// Every semantic fault the history walk found.
    #[must_use]
    pub fn findings(&self) -> &[HistoryError] {
        &self.findings
    }

    /// How many history record bodies were decoded through the one decoder.
    #[must_use]
    pub const fn records_decoded(&self) -> usize {
        self.records_decoded
    }

    /// Whether both walks saw everything whole and found nothing wrong.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.substrate.is_clean() && self.findings.is_empty()
    }
}

impl fmt::Display for HistoryVerificationReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.substrate)?;
        writeln!(f, "{} history records decoded", self.records_decoded)?;
        for finding in &self.findings {
            writeln!(f, "FAULT    {finding}")?;
        }
        Ok(())
    }
}

/// Verifies a reopened store's history exhaustively.
///
/// The substrate half is [`giwri_store::verify`] unchanged: this crate does not
/// reimplement the walk that establishes every admission's body is present and
/// verifies under the identity that named it. What it adds above that is the
/// semantic half — decoding each history body through the one decoder and
/// assembling them through the one validator — so verification cannot conclude
/// that a history is sound by a rule ordinary reads do not apply. Where an
/// ordinary read fails fast on the first fault, this walk records each
/// independent fault and continues, so one report holds everything the domain
/// refuses.
#[must_use]
pub fn verify_history<P, R>(content: &ContentStore<P>, registry: &R) -> HistoryVerificationReport
where
    P: PhysicalObjectStore + giwri_store::EnumeratesContent,
    R: RecordRegistry,
{
    let substrate = verify(content, registry);
    let (records_decoded, findings) = match read_records_exhaustively(content, registry) {
        Ok((records, mut findings)) => {
            let records_decoded = records.len();
            let (_, faults) = HistoryClosure::settle(records, true);
            findings.extend(faults);
            (records_decoded, findings)
        }
        // A storage failure is already the substrate walk's finding; this
        // walk reports only what the domain refused.
        Err(_) => (0, Vec::new()),
    };
    HistoryVerificationReport {
        substrate,
        findings,
        records_decoded,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_fixture as fixture;
    use crate::history_query::{Selection, advance_frontier, effective_parents, scion, tethered};
    use crate::record_body::HistoryName;
    use giwri_store::AssumedDurable;
    use giwri_store::{
        ContentStore, DurabilityObservation, MemoryObjectStore, MemoryRecordRegistry,
        RecordingDurability, RegistryFailPoint,
    };
    use std::collections::BTreeSet;
    use std::sync::Arc;

    const GRIMOIRE: u64 = 1;
    const OTHER_GRIMOIRE: u64 = 2;
    const R1: u64 = 10;
    const R2: u64 = 11;
    const R3: u64 = 12;
    const D4: u64 = 13;
    const D5: u64 = 14;
    const STABLE: u64 = 30;
    const A1: u64 = 40;

    fn grimoire() -> GrimoireId {
        fixture::identity_at(GRIMOIRE)
    }

    fn stable() -> BloodlineId {
        fixture::identity_at(STABLE)
    }

    fn revision(index: u64) -> RitualRevisionId {
        fixture::identity_at(index)
    }

    /// A Grimoire with a root, one child, one unresolved revision beneath it,
    /// and a Bloodline selecting the root.
    fn base() -> Vec<HistoryRecord> {
        vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire()).into(),
            fixture::child(R2, grimoire(), &[R1]).into(),
            fixture::unresolved(D4, grimoire()).into(),
            fixture::child(D5, grimoire(), &[D4]).into(),
            fixture::bloodline(STABLE, grimoire(), "stable").into(),
            fixture::advance(A1, stable(), R1, &[]).into(),
        ]
    }

    fn history() -> HistoryClosure {
        HistoryClosure::assemble(base()).expect("the base history is sound")
    }

    #[derive(Clone, Copy)]
    struct ReplicaBranch {
        label: &'static str,
        first_revision: u64,
        tip_revision: u64,
        first_advance: u64,
        tip_advance: u64,
    }

    #[derive(Clone, Copy)]
    struct ReplicaFixture {
        grimoire: u64,
        root: u64,
        shared_child: u64,
        unresolved: u64,
        unresolved_child: u64,
        tether: u64,
        other_grimoire: u64,
        other_root: u64,
        derivation: u64,
        bloodline: u64,
        initial_advance: u64,
        branches: [ReplicaBranch; 3],
    }

    fn replica_fixture() -> ReplicaFixture {
        ReplicaFixture {
            grimoire: 1,
            root: 10,
            shared_child: 11,
            unresolved: 13,
            unresolved_child: 14,
            tether: 50,
            other_grimoire: 2,
            other_root: 20,
            derivation: 51,
            bloodline: 30,
            initial_advance: 40,
            branches: [
                ReplicaBranch {
                    label: "replica-a",
                    first_revision: 101,
                    tip_revision: 102,
                    first_advance: 201,
                    tip_advance: 202,
                },
                ReplicaBranch {
                    label: "replica-b",
                    first_revision: 111,
                    tip_revision: 112,
                    first_advance: 211,
                    tip_advance: 212,
                },
                ReplicaBranch {
                    label: "replica-c",
                    first_revision: 121,
                    tip_revision: 122,
                    first_advance: 221,
                    tip_advance: 222,
                },
            ],
        }
    }

    /// Reverse the identity ordering of the three semantic tips while keeping
    /// every explicit parent and observed-frontier relationship attached to its
    /// branch. If a projection changes meaning under this permutation, it was
    /// using identity order as causality.
    fn replica_fixture_with_reordered_tip_ids() -> ReplicaFixture {
        let mut fixture = replica_fixture();
        fixture.branches[0].tip_revision = 122;
        fixture.branches[1].tip_revision = 112;
        fixture.branches[2].tip_revision = 102;
        fixture
    }

    fn shared_replica_records(fixture: ReplicaFixture) -> Vec<HistoryRecord> {
        let grimoire = fixture::identity_at::<GrimoireId>(fixture.grimoire);
        let other_grimoire = fixture::identity_at::<GrimoireId>(fixture.other_grimoire);
        let bloodline = fixture::identity_at::<BloodlineId>(fixture.bloodline);
        vec![
            fixture::grimoire(fixture.grimoire).into(),
            fixture::root(fixture.root, grimoire).into(),
            fixture::child(fixture.shared_child, grimoire, &[fixture.root]).into(),
            fixture::unresolved(fixture.unresolved, grimoire).into(),
            fixture::child(fixture.unresolved_child, grimoire, &[fixture.unresolved]).into(),
            fixture::tether(fixture.tether, fixture.unresolved, &[fixture.shared_child]).into(),
            fixture::grimoire(fixture.other_grimoire).into(),
            fixture::root(fixture.other_root, other_grimoire).into(),
            fixture::derivation(fixture.derivation, fixture.shared_child, fixture.other_root)
                .into(),
            fixture::bloodline(fixture.bloodline, grimoire, "stable").into(),
            fixture::advance(fixture.initial_advance, bloodline, fixture.root, &[]).into(),
        ]
    }

    fn branch_records(fixture: ReplicaFixture, branch: ReplicaBranch) -> Vec<HistoryRecord> {
        let grimoire = fixture::identity_at::<GrimoireId>(fixture.grimoire);
        let bloodline = fixture::identity_at::<BloodlineId>(fixture.bloodline);
        vec![
            fixture::child(branch.first_revision, grimoire, &[fixture.shared_child]).into(),
            fixture::advance(
                branch.first_advance,
                bloodline,
                branch.first_revision,
                &[fixture.initial_advance],
            )
            .into(),
            fixture::child(branch.tip_revision, grimoire, &[branch.first_revision]).into(),
            fixture::advance(
                branch.tip_advance,
                bloodline,
                branch.tip_revision,
                &[branch.first_advance],
            )
            .into(),
        ]
    }

    fn replica_records(fixture: ReplicaFixture, branch: ReplicaBranch) -> Vec<HistoryRecord> {
        let mut records = shared_replica_records(fixture);
        records.extend(branch_records(fixture, branch));
        records
    }

    fn replica_closure(
        fixture: ReplicaFixture,
        branch: ReplicaBranch,
        reverse_records: bool,
    ) -> HistoryClosure {
        let mut records = replica_records(fixture, branch);
        if reverse_records {
            records.reverse();
        }
        HistoryClosure::assemble(records).expect("each replica holds a sound causal branch")
    }

    /// The production API intentionally exposes no merge command: this test
    /// composes the canonical held records through the one trusted assembly
    /// validator, just as a future transport adapter will.
    fn records_of(history: &HistoryClosure) -> Vec<HistoryRecord> {
        let mut records = Vec::with_capacity(history.len());
        records.extend(history.grimoires.values().cloned().map(Into::into));
        records.extend(history.revisions.values().cloned().map(Into::into));
        records.extend(history.tethers.values().cloned().map(Into::into));
        records.extend(history.bloodlines.values().cloned().map(Into::into));
        records.extend(history.advances.values().cloned().map(Into::into));
        records.extend(history.derivations.values().cloned().map(Into::into));
        records
    }

    fn joined(left: &HistoryClosure, right: &HistoryClosure) -> HistoryResult<HistoryClosure> {
        let mut records = records_of(left);
        records.extend(records_of(right));
        HistoryClosure::assemble(records)
    }

    fn claimed_branch_labels(
        history: &HistoryClosure,
        fixture: ReplicaFixture,
    ) -> BTreeSet<&'static str> {
        let claimants = scion(history, fixture::identity_at(fixture.bloodline)).claimants();
        assert_eq!(claimants.len(), fixture.branches.len());
        claimants
            .into_iter()
            .map(|claimant| {
                fixture
                    .branches
                    .iter()
                    .find(|branch| {
                        fixture::identity_at::<RitualRevisionId>(branch.tip_revision) == claimant
                    })
                    .map(|branch| branch.label)
                    .expect("every maximal claimant is one replica's explicit tip")
            })
            .collect()
    }

    fn assert_explicit_replica_edges(history: &HistoryClosure, fixture: ReplicaFixture) {
        let bloodline = fixture::identity_at::<BloodlineId>(fixture.bloodline);
        let initial_advance = fixture::identity_at::<BloodlineAdvanceId>(fixture.initial_advance);
        for branch in fixture.branches {
            let first_revision = fixture::identity_at::<RitualRevisionId>(branch.first_revision);
            let tip_revision = fixture::identity_at::<RitualRevisionId>(branch.tip_revision);
            let first_advance = fixture::identity_at::<BloodlineAdvanceId>(branch.first_advance);
            let tip_advance = fixture::identity_at::<BloodlineAdvanceId>(branch.tip_advance);

            assert_eq!(
                history
                    .revision(first_revision)
                    .expect("first branch revision is present")
                    .ancestry()
                    .intrinsic_parents(),
                &[fixture::identity_at(fixture.shared_child)]
            );
            assert_eq!(
                history
                    .revision(tip_revision)
                    .expect("tip revision is present")
                    .ancestry()
                    .intrinsic_parents(),
                &[first_revision]
            );
            assert_eq!(
                history
                    .advance(first_advance)
                    .expect("first branch advance is present")
                    .observed_frontier()
                    .as_slice(),
                &[initial_advance]
            );
            assert_eq!(
                history
                    .advance(tip_advance)
                    .expect("tip branch advance is present")
                    .observed_frontier()
                    .as_slice(),
                &[first_advance]
            );
            assert_eq!(
                history.advance(tip_advance).expect("present").bloodline(),
                bloodline
            );
        }

        let unresolved = fixture::identity_at::<RitualRevisionId>(fixture.unresolved);
        assert_eq!(
            effective_parents(history, unresolved),
            vec![fixture::identity_at(fixture.shared_child)],
            "the copied TetherResolution remains an explicit causal parent"
        );
        assert!(tethered(history, unresolved));
        let derivation = history
            .derivation(fixture::identity_at(fixture.derivation))
            .expect("the copied cross-Grimoire relation remains present");
        assert_eq!(
            derivation.source_revision(),
            fixture::identity_at(fixture.shared_child)
        );
        assert_eq!(
            derivation.destination_root(),
            fixture::identity_at(fixture.other_root)
        );
    }

    fn record_authority_at(utc_ms: i64) -> giwri_domain::AuthorityContext {
        let authority = fixture::authority();
        giwri_domain::AuthorityContext::new(
            giwri_domain::ObservationTimestamp::new(utc_ms, authority.timestamp().clock()),
            authority.principal().clone(),
            authority.invocation().clone(),
            authority.project(),
        )
    }

    fn with_timestamp(record: HistoryRecord, utc_ms: i64) -> HistoryRecord {
        let authority = record_authority_at(utc_ms);
        match record {
            HistoryRecord::Grimoire(record) => {
                Grimoire::new(record.id(), authority, record.label().cloned()).into()
            }
            HistoryRecord::RitualRevision(record) => RitualRevision::new(
                record.id(),
                record.grimoire(),
                record.ancestry().clone(),
                record.document_snapshot(),
                record.normalized().clone(),
                record.normalization_schema(),
                authority,
                record.authorship().cloned(),
                record.source().cloned(),
            )
            .expect("the original revision's typed fields remain valid")
            .into(),
            HistoryRecord::TetherResolution(record) => TetherResolution::new(
                record.id(),
                record.subject(),
                crate::ritual_revision::ParentSet::assert(
                    "fixture:retimestamped-tether",
                    record.parents().to_vec(),
                )
                .expect("the original parent set remains canonical"),
                authority,
            )
            .into(),
            HistoryRecord::Bloodline(record) => Bloodline::new(
                record.id(),
                record.grimoire(),
                record.name().clone(),
                authority,
            )
            .into(),
            HistoryRecord::BloodlineAdvance(record) => BloodlineAdvance::new(
                record.id(),
                record.bloodline(),
                record.target(),
                record.observed_frontier().clone(),
                authority,
            )
            .into(),
            HistoryRecord::GrimoireDerivation(record) => GrimoireDerivation::new(
                record.id(),
                record.source_revision(),
                record.destination_root(),
                authority,
            )
            .into(),
        }
    }

    fn assert_every_join_order_converges(
        replicas: &[HistoryClosure; 3],
        expected: &HistoryClosure,
        fixture: ReplicaFixture,
        expected_labels: &BTreeSet<&'static str>,
    ) {
        // The six arrival permutations and both binary groupings must agree.
        // Every intermediate join re-enters the same history validator; no
        // timestamp, UUID, or ingestion order selects one branch.
        for [first, second, third] in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let left_grouped = joined(
                &joined(&replicas[first], &replicas[second]).expect("the first pair converges"),
                &replicas[third],
            )
            .expect("left-associated union converges");
            let right_grouped = joined(
                &replicas[first],
                &joined(&replicas[second], &replicas[third]).expect("the second pair converges"),
            )
            .expect("right-associated union converges");

            assert_eq!(left_grouped, right_grouped);
            assert_eq!(left_grouped, *expected);
            assert_eq!(
                claimed_branch_labels(&left_grouped, fixture),
                *expected_labels
            );
            assert_eq!(
                scion(&left_grouped, fixture::identity_at(fixture.bloodline)),
                scion(expected, fixture::identity_at(fixture.bloodline))
            );
            assert_explicit_replica_edges(&left_grouped, fixture);
        }
    }

    fn assert_tip_identity_order_is_not_causality(expected_labels: &BTreeSet<&'static str>) {
        // Reverse the identities assigned to semantic tips. Canonical
        // presentation order changes, but claimant roles and causal edges do not.
        let reordered_fixture = replica_fixture_with_reordered_tip_ids();
        let reordered = reordered_fixture
            .branches
            .map(|branch| replica_closure(reordered_fixture, branch, false));
        let reordered_join = joined(
            &joined(&reordered[2], &reordered[0]).expect("reordered pair converges"),
            &reordered[1],
        )
        .expect("reordered identity union converges");
        assert_eq!(
            claimed_branch_labels(&reordered_join, reordered_fixture),
            *expected_labels
        );
        assert_explicit_replica_edges(&reordered_join, reordered_fixture);
        assert_eq!(
            scion(
                &reordered_join,
                fixture::identity_at(reordered_fixture.bloodline)
            )
            .claimants(),
            vec![
                fixture::identity_at::<RitualRevisionId>(102),
                fixture::identity_at::<RitualRevisionId>(112),
                fixture::identity_at::<RitualRevisionId>(122),
            ],
            "canonical identity order is not a causal choice"
        );
    }

    fn assert_timestamps_do_not_define_causality(
        fixture: ReplicaFixture,
        expected: &HistoryClosure,
        expected_labels: &BTreeSet<&'static str>,
    ) {
        // Every branch tip is causally downstream while carrying an earlier
        // wall clock than its predecessor.
        let mut retimestamped = Vec::new();
        for branch in fixture.branches {
            for record in replica_records(fixture, branch) {
                let utc_ms = match &record {
                    HistoryRecord::BloodlineAdvance(advance)
                        if advance.id()
                            == fixture::identity_at::<BloodlineAdvanceId>(branch.first_advance) =>
                    {
                        2_000
                    }
                    HistoryRecord::BloodlineAdvance(advance)
                        if advance.id()
                            == fixture::identity_at::<BloodlineAdvanceId>(branch.tip_advance) =>
                    {
                        1_000
                    }
                    _ => 0,
                };
                retimestamped.push(with_timestamp(record, utc_ms));
            }
        }
        let retimestamped = HistoryClosure::assemble(retimestamped)
            .expect("timestamp order cannot invalidate explicit history edges");
        assert_eq!(
            claimed_branch_labels(&retimestamped, fixture),
            *expected_labels
        );
        assert_eq!(
            scion(&retimestamped, fixture::identity_at(fixture.bloodline)).claimants(),
            scion(expected, fixture::identity_at(fixture.bloodline)).claimants()
        );
        assert_explicit_replica_edges(&retimestamped, fixture);
        for branch in fixture.branches {
            let first = retimestamped
                .advance(fixture::identity_at(branch.first_advance))
                .expect("first advance is present");
            let tip = retimestamped
                .advance(fixture::identity_at(branch.tip_advance))
                .expect("tip advance is present");
            assert!(
                tip.authority().timestamp().utc_ms() < first.authority().timestamp().utc_ms(),
                "the explicit causal descendant intentionally has an earlier wall clock"
            );
        }
    }

    fn assert_divergent_copy_fails_as_integrity_error(
        fixture: ReplicaFixture,
        expected: &HistoryClosure,
    ) {
        let mut forged_records = replica_records(fixture, fixture.branches[0]);
        let forged_grimoire = Grimoire::new(
            fixture::identity_at(fixture.grimoire),
            fixture::authority(),
            Some(HistoryName::new("fixture", "forged-copy").expect("recordable")),
        );
        let original = forged_records
            .iter_mut()
            .find(|record| record.id() == forged_grimoire.id().as_record_id())
            .expect("the replica carries the copied Grimoire");
        *original = forged_grimoire.into();
        let forged_replica = HistoryClosure::assemble(forged_records)
            .expect("the changed body is valid in isolation");
        let divergent = joined(expected, &forged_replica)
            .expect_err("one identity cannot add a competing body");
        assert!(matches!(
            divergent.kind(),
            HistoryErrorKind::DivergentRecordBody(_)
        ));
    }

    #[test]
    fn three_replica_history_union_converges_without_inventing_causality() {
        let fixture = replica_fixture();
        let replicas = fixture
            .branches
            .map(|branch| replica_closure(fixture, branch, true));
        let expected = HistoryClosure::assemble(replicas.iter().flat_map(records_of).collect())
            .expect("three compatible replicas have one identity-preserving closure");
        let expected_labels = BTreeSet::from(["replica-a", "replica-b", "replica-c"]);
        assert_eq!(claimed_branch_labels(&expected, fixture), expected_labels);
        assert_explicit_replica_edges(&expected, fixture);
        assert_eq!(
            advance_frontier(&expected, fixture::identity_at(fixture.bloodline)),
            fixture
                .branches
                .map(|branch| fixture::identity_at::<BloodlineAdvanceId>(branch.tip_advance))
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
            "each replica's causal tip remains maximal"
        );
        assert_eq!(
            expected.len(),
            shared_replica_records(fixture).len()
                + fixture
                    .branches
                    .iter()
                    .map(|branch| branch_records(fixture, *branch).len())
                    .sum::<usize>()
        );

        assert_every_join_order_converges(&replicas, &expected, fixture, &expected_labels);

        // Union is idempotent for copied observations, not just commutative and
        // associative across distinct replica branches.
        assert_eq!(
            joined(&expected, &expected).expect("copy is idempotent"),
            expected
        );

        assert_tip_identity_order_is_not_causality(&expected_labels);
        assert_timestamps_do_not_define_causality(fixture, &expected, &expected_labels);
        assert_divergent_copy_fails_as_integrity_error(fixture, &expected);
    }

    fn refused(records: Vec<HistoryRecord>) -> HistoryError {
        HistoryClosure::assemble(records).expect_err("the history is not sound")
    }

    #[test]
    fn an_empty_history_knows_nothing_and_says_so() {
        let empty = HistoryClosure::new();
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert_eq!(empty, HistoryClosure::default());
        assert!(empty.grimoire(grimoire()).is_none());
        assert!(empty.revision(revision(R1)).is_none());
        assert!(empty.tether(fixture::identity_at(20)).is_none());
        assert!(empty.bloodline(stable()).is_none());
        assert!(empty.advance(fixture::identity_at(A1)).is_none());
        assert!(empty.derivation(fixture::identity_at(50)).is_none());
        assert_eq!(
            empty.tethers_of(revision(D4)),
            Vec::<&TetherResolution>::new()
        );
        assert!(format!("{empty:?}").contains("HistoryClosure"));

        let assembled = history();
        assert_eq!(assembled.len(), 7);
        assert!(!assembled.is_empty());
    }

    /// Invariant 1, both directions. The forged edge fails closed through the
    /// same path a read or a verification would have used.
    #[test]
    fn revision_parentage_is_strictly_intra_grimoire() {
        let mut records = base();
        records.push(fixture::grimoire(OTHER_GRIMOIRE).into());
        records.push(fixture::root(20, fixture::identity_at(OTHER_GRIMOIRE)).into());
        HistoryClosure::assemble(records.clone()).expect("two Grimoires side by side are fine");

        // A revision of the second Grimoire naming a parent in the first.
        records.push(fixture::child(21, fixture::identity_at(OTHER_GRIMOIRE), &[R1]).into());
        let fault = refused(records);
        assert_eq!(fault.kind(), &HistoryErrorKind::CrossGrimoireParent);
        assert_eq!(fault.location(), fixture::rendered::<RitualRevisionId>(21));
    }

    /// Invariant 3: a tether's asserted parents are intra-Grimoire too, so the
    /// quieter door is not a way around invariant 1.
    #[test]
    fn tether_parentage_is_strictly_intra_grimoire() {
        let mut records = base();
        records.push(fixture::grimoire(OTHER_GRIMOIRE).into());
        records.push(fixture::root(20, fixture::identity_at(OTHER_GRIMOIRE)).into());
        records.push(fixture::tether(21, D4, &[20]).into());

        assert_eq!(
            refused(records).kind(),
            &HistoryErrorKind::CrossGrimoireParent
        );
    }

    /// Invariant 3: a tether may target only an `Unresolved` subject.
    #[test]
    fn a_tether_resolves_only_an_unresolved_subject() {
        let mut sound = base();
        sound.push(fixture::tether(20, D4, &[R2]).into());
        let closure = HistoryClosure::assemble(sound).expect("D4 was recorded as Unresolved");
        assert_eq!(closure.tethers_of(revision(D4)).len(), 1);
        assert!(closure.tether(fixture::identity_at(20)).is_some());

        for settled in [R1, R2] {
            let mut records = base();
            records.push(fixture::tether(21, settled, &[R1]).into());
            assert_eq!(
                refused(records).kind(),
                &HistoryErrorKind::TetherSubjectNotUnresolved,
                "for revision {settled}"
            );
        }
    }

    /// Invariant 3: composed ancestry stays acyclic. Asserting a descendant as a
    /// parent of its own ancestor is refused.
    #[test]
    fn composed_tether_ancestry_stays_acyclic() {
        let mut records = base();
        // D5 already descends from D4, so tethering D4 beneath D5 would close a
        // loop; so would naming D4 as its own parent.
        records.push(fixture::tether(20, D4, &[D5]).into());
        assert_eq!(refused(records).kind(), &HistoryErrorKind::AncestryCycle);

        let mut records = base();
        records.push(fixture::tether(21, D4, &[D4]).into());
        assert_eq!(refused(records).kind(), &HistoryErrorKind::AncestryCycle);

        // Mutually referential parentage can never resolve, and fails closed on
        // the referent the assembly was still waiting for rather than looping.
        let cycle = refused(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::child(R2, grimoire(), &[R3]).into(),
            fixture::child(R3, grimoire(), &[R2]).into(),
        ]);
        assert!(matches!(cycle.kind(), HistoryErrorKind::UnknownReferent(_)));
    }

    /// Invariant 4, both directions.
    #[test]
    fn a_grimoire_has_exactly_one_affirmative_root() {
        let mut records = base();
        records.push(fixture::root(20, grimoire()).into());
        let fault = refused(records);
        assert_eq!(fault.kind(), &HistoryErrorKind::MultipleGrimoireRoots);
        assert_eq!(fault.location(), fixture::rendered::<RitualRevisionId>(20));

        // A second Grimoire's own root is not a second root of the first.
        let mut records = base();
        records.push(fixture::grimoire(OTHER_GRIMOIRE).into());
        records.push(fixture::root(21, fixture::identity_at(OTHER_GRIMOIRE)).into());
        HistoryClosure::assemble(records).expect("each Grimoire has its own root");
    }

    #[test]
    fn every_record_names_a_referent_this_history_holds() {
        let unknown_grimoire = fixture::identity_at::<GrimoireId>(99);
        let cases: [(HistoryRecord, RecordId); 6] = [
            (
                fixture::root(20, unknown_grimoire).into(),
                unknown_grimoire.as_record_id(),
            ),
            (
                fixture::bloodline(31, unknown_grimoire, "other").into(),
                unknown_grimoire.as_record_id(),
            ),
            (
                fixture::tether(20, 99, &[R1]).into(),
                fixture::identity_at::<RitualRevisionId>(99).as_record_id(),
            ),
            (
                fixture::advance(41, fixture::identity_at(99), R1, &[]).into(),
                fixture::identity_at::<BloodlineId>(99).as_record_id(),
            ),
            (
                fixture::advance(41, stable(), 99, &[]).into(),
                fixture::identity_at::<RitualRevisionId>(99).as_record_id(),
            ),
            (
                fixture::derivation(50, 99, R1).into(),
                fixture::identity_at::<RitualRevisionId>(99).as_record_id(),
            ),
        ];
        for (record, referent) in cases {
            let mut records = base();
            records.push(record);
            assert_eq!(
                refused(records).kind(),
                &HistoryErrorKind::UnknownReferent(referent)
            );
        }

        // An advance whose observed frontier names an advance nobody recorded.
        let mut records = base();
        records.push(fixture::advance(41, stable(), R2, &[99]).into());
        assert_eq!(
            refused(records).kind(),
            &HistoryErrorKind::UnknownReferent(
                fixture::identity_at::<BloodlineAdvanceId>(99).as_record_id()
            )
        );
    }

    #[test]
    fn selection_authority_is_checked_against_the_bloodlines_own_grimoire() {
        // A target in another Grimoire.
        let mut records = base();
        records.push(fixture::grimoire(OTHER_GRIMOIRE).into());
        records.push(fixture::root(20, fixture::identity_at(OTHER_GRIMOIRE)).into());
        records.push(fixture::advance(41, stable(), 20, &[]).into());
        assert_eq!(
            refused(records).kind(),
            &HistoryErrorKind::AdvanceTargetOutsideGrimoire
        );

        // An untethered target: a Bloodline traverses root-connected ancestry.
        let mut records = base();
        records.push(fixture::advance(41, stable(), D4, &[]).into());
        assert_eq!(
            refused(records).kind(),
            &HistoryErrorKind::AdvanceTargetUntethered
        );

        // A frontier naming another Bloodline's advance.
        let mut records = base();
        records.push(fixture::bloodline(31, grimoire(), "experiment").into());
        records.push(fixture::advance(41, fixture::identity_at(31), R1, &[]).into());
        records.push(fixture::advance(42, stable(), R2, &[41]).into());
        assert_eq!(
            refused(records).kind(),
            &HistoryErrorKind::ForeignFrontierAdvance
        );
    }

    /// Ordinary advancement continues the frontier it observed: the target is
    /// one of that frontier's targets, or descends from one.
    #[test]
    fn advancement_is_ancestry_monotonic_relative_to_its_observed_frontier() {
        let mut records = base();
        records.push(fixture::child(R3, grimoire(), &[R2]).into());
        // Forward to a descendant, and idempotently onto the same revision.
        records.push(fixture::advance(41, stable(), R3, &[A1]).into());
        records.push(fixture::advance(42, stable(), R3, &[41]).into());
        let closure = HistoryClosure::assemble(records).expect("both continue the line");
        assert_eq!(scion(&closure, stable()), Selection::Scion(revision(R3)));

        // Backwards onto an ancestor of the observed target.
        let mut records = base();
        records.push(fixture::child(R3, grimoire(), &[R2]).into());
        records.push(fixture::advance(41, stable(), R3, &[A1]).into());
        records.push(fixture::advance(42, stable(), R2, &[41]).into());
        assert_eq!(
            refused(records).kind(),
            &HistoryErrorKind::NonMonotonicAdvance
        );

        // Sideways onto an unrelated sibling.
        let mut records = base();
        records.push(fixture::child(R3, grimoire(), &[R1]).into());
        records.push(fixture::advance(41, stable(), R2, &[A1]).into());
        records.push(fixture::advance(42, stable(), R3, &[41]).into());
        assert_eq!(
            refused(records).kind(),
            &HistoryErrorKind::NonMonotonicAdvance
        );

        // A first selection observes nothing and may name any tethered revision.
        let mut records = base();
        records.push(fixture::bloodline(31, grimoire(), "experiment").into());
        records.push(fixture::advance(41, fixture::identity_at(31), R2, &[]).into());
        HistoryClosure::assemble(records).expect("a first selection is unconstrained");
    }

    /// Invariant on cross-Grimoire derivation, both directions.
    #[test]
    fn a_fork_crosses_a_grimoire_boundary_into_an_affirmative_root() {
        let mut records = base();
        records.push(fixture::grimoire(OTHER_GRIMOIRE).into());
        records.push(fixture::root(20, fixture::identity_at(OTHER_GRIMOIRE)).into());
        records.push(fixture::derivation(50, R2, 20).into());
        let closure = HistoryClosure::assemble(records.clone()).expect("a well-formed fork");
        let derivation = closure
            .derivation(fixture::identity_at(50))
            .expect("recorded");
        assert_eq!(derivation.source_revision(), revision(R2));
        assert_eq!(derivation.destination_root(), revision(20));

        // Within one Grimoire it is not a fork.
        let mut same = base();
        same.push(fixture::derivation(51, R1, R2).into());
        assert_eq!(
            refused(same).kind(),
            &HistoryErrorKind::DerivationWithinOneGrimoire
        );

        // The destination must be its Grimoire's affirmative Root.
        let mut not_root = records;
        not_root.push(fixture::child(21, fixture::identity_at(OTHER_GRIMOIRE), &[20]).into());
        not_root.push(fixture::derivation(52, R2, 21).into());
        assert_eq!(
            refused(not_root).kind(),
            &HistoryErrorKind::DerivationDestinationNotRoot
        );
    }

    /// **Attribution survives an identity-compatible history join.** Two
    /// replicas of one project each record a fact the other has not seen. The
    /// join is an identity-preserving union rather than a rewrite, so both
    /// legitimate concurrent facts survive it — and every record in the joined
    /// history still says which project recorded it, because the attribution is
    /// inside the body the union preserves.
    #[test]
    fn attribution_survives_an_identity_compatible_join_between_two_replicas() {
        const HERE: u64 = 15;
        const THERE: u64 = 16;

        let mut union = base();
        union.push(fixture::child(HERE, grimoire(), &[R2]).into());
        union.extend(base());
        union.push(fixture::child(THERE, grimoire(), &[R2]).into());

        let joined = HistoryClosure::assemble(union).expect("two replicas of one project converge");

        assert!(
            joined.revision(revision(HERE)).is_some() && joined.revision(revision(THERE)).is_some(),
            "legitimate concurrent facts both survive the join"
        );

        let project = fixture::project();
        for record in joined.revisions() {
            assert_eq!(
                record.authority().project(),
                project,
                "the join preserves what each body said, attribution included"
            );
        }
        assert_eq!(
            joined
                .grimoire(grimoire())
                .expect("the Grimoire is in the joined history")
                .authority()
                .project(),
            project
        );
    }

    /// Copied observations reconverge by identity; a different body under one
    /// identity is an integrity failure that changes nothing.
    #[test]
    fn one_identity_converges_with_its_own_body_and_refuses_another() {
        let mut closure = history();
        let before = closure.clone();

        for record in base() {
            closure
                .absorb(record)
                .expect("re-absorbing an identical observation converges");
        }
        assert_eq!(closure, before, "convergence changes nothing");

        let relabelled = Grimoire::new(
            fixture::identity_at(GRIMOIRE),
            fixture::authority(),
            Some(HistoryName::new("here", "renamed").expect("recordable")),
        );
        let fault = closure
            .absorb(relabelled.into())
            .expect_err("one identity names one body");
        assert!(matches!(
            fault.kind(),
            HistoryErrorKind::DivergentRecordBody(_)
        ));
        assert_eq!(closure, before, "a refused absorption changes nothing");

        // Every family reports the same way.
        for record in [
            HistoryRecord::from(fixture::revision(
                R1,
                grimoire(),
                crate::ritual_revision::Ancestry::Unresolved,
            )),
            fixture::bloodline(STABLE, grimoire(), "renamed").into(),
            fixture::advance(A1, stable(), R2, &[]).into(),
        ] {
            assert!(matches!(
                closure
                    .absorb(record)
                    .expect_err("one identity names one body")
                    .kind(),
                HistoryErrorKind::DivergentRecordBody(_)
            ));
        }

        let mut with_tether = history();
        with_tether
            .absorb(fixture::tether(20, D4, &[R2]).into())
            .expect("a sound tether");
        with_tether
            .absorb(fixture::tether(20, D4, &[R2]).into())
            .expect("converges");
        assert_eq!(with_tether.tethers_of(revision(D4)).len(), 1);
        assert!(matches!(
            with_tether
                .absorb(fixture::tether(20, D4, &[R1]).into())
                .expect_err("a different body")
                .kind(),
            HistoryErrorKind::DivergentRecordBody(_)
        ));

        let mut with_derivation = history();
        with_derivation
            .absorb(fixture::grimoire(OTHER_GRIMOIRE).into())
            .expect("second Grimoire");
        with_derivation
            .absorb(fixture::root(20, fixture::identity_at(OTHER_GRIMOIRE)).into())
            .expect("its root");
        with_derivation
            .absorb(fixture::derivation(50, R2, 20).into())
            .expect("a fork");
        with_derivation
            .absorb(fixture::derivation(50, R2, 20).into())
            .expect("converges");
        assert!(matches!(
            with_derivation
                .absorb(fixture::derivation(50, R1, 20).into())
                .expect_err("a different body")
                .kind(),
            HistoryErrorKind::DivergentRecordBody(_)
        ));
    }

    /// Assembly meets the same validation whichever order records arrive in.
    #[test]
    fn assembly_defers_referents_rather_than_requiring_dependency_order() {
        let mut reversed = base();
        reversed.reverse();
        assert_eq!(
            HistoryClosure::assemble(reversed).expect("order does not change validity"),
            history()
        );

        // A record whose referent nothing will ever supply fails closed.
        let orphan = refused(vec![fixture::root(R1, grimoire()).into()]);
        assert_eq!(
            orphan.kind(),
            &HistoryErrorKind::UnknownReferent(grimoire().as_record_id())
        );
        assert!(
            HistoryClosure::assemble(Vec::new())
                .expect("nothing is a valid history")
                .is_empty()
        );
    }

    /// The genuinely local rules refuse writes that a converged history must
    /// still be able to hold.
    #[test]
    fn direct_authoring_refuses_what_convergence_must_still_represent() {
        let closure = history();

        let collision = fixture::bloodline(31, grimoire(), "stable");
        let refused_name = closure
            .check_bloodline_creation(&collision)
            .expect_err("this Grimoire already maintains a 'stable'");
        assert_eq!(
            refused_name.kind(),
            &HistoryErrorKind::DuplicateBloodlineName("stable".to_owned())
        );
        closure
            .check_bloodline_creation(&fixture::bloodline(31, grimoire(), "experiment"))
            .expect("a distinct name is fine");
        closure
            .check_bloodline_creation(&fixture::bloodline(STABLE, grimoire(), "stable"))
            .expect("re-offering the same Bloodline is not a collision");
        closure
            .check_bloodline_creation(&fixture::bloodline(
                31,
                fixture::identity_at(OTHER_GRIMOIRE),
                "stable",
            ))
            .expect("another Grimoire may maintain its own 'stable'");

        // Yet absorption accepts the collision, because divergence is preserved.
        let mut records = base();
        records.push(collision.clone().into());
        let converged = HistoryClosure::assemble(records).expect("both remain valid");
        assert_eq!(converged.bloodlines_of(grimoire()).len(), 2);

        // An advance must observe this replica's whole current frontier.
        closure
            .check_advance(&fixture::advance(41, stable(), R2, &[A1]))
            .expect("A1 is the current frontier");
        let stale = closure
            .check_advance(&fixture::advance(41, stable(), R2, &[]))
            .expect_err("the frontier is not empty");
        assert_eq!(stale.kind(), &HistoryErrorKind::StaleObservedFrontier);

        // Yet absorption accepts the stale-frontier advance, which is exactly
        // how legitimate rival Scion claimants arise.
        let mut records = base();
        records.push(fixture::child(R3, grimoire(), &[R2]).into());
        records.push(fixture::advance(41, stable(), R2, &[A1]).into());
        records.push(fixture::advance(42, stable(), R3, &[A1]).into());
        let divergent = HistoryClosure::assemble(records).expect("both are truthful");
        assert_eq!(
            scion(&divergent, stable()),
            Selection::Rival(vec![revision(R2), revision(R3)])
        );
        assert_eq!(collision.name().as_str(), "stable");
    }

    #[test]
    fn a_record_body_is_decoded_under_the_identity_that_was_admitted() {
        for record in base() {
            let bytes = record.to_canonical_bytes().expect("encodes");
            assert_eq!(
                HistoryRecord::decode(record.id(), &bytes).expect("reads back"),
                record
            );
            assert!(record.digest_domain().as_str().contains("history"));
        }

        // A registry association naming one record with another's bytes.
        let grimoire = fixture::grimoire(GRIMOIRE);
        let bytes = grimoire.to_canonical_bytes().expect("encodes");
        let other = fixture::identity_at::<GrimoireId>(OTHER_GRIMOIRE).as_record_id();
        let fault = HistoryRecord::decode(other, &bytes)
            .expect_err("the body carries a different identity");
        assert!(matches!(
            fault.kind(),
            HistoryErrorKind::DivergentRecordBody(_)
        ));

        // A family outside the history authority set.
        let waking = RecordId::new(RecordKind::Waking, fixture::uuid_at(1)).expect("v7");
        assert_eq!(
            HistoryRecord::decode(waking, &bytes)
                .expect_err("not a history record")
                .kind(),
            &HistoryErrorKind::NotAHistoryRecord(RecordKind::Waking)
        );

        assert_eq!(HistoryRecord::KINDS.len(), 6);
        assert!(HistoryRecord::KINDS.contains(&RecordKind::GrimoireDerivation));
    }

    #[test]
    fn a_record_that_cannot_be_encoded_is_not_preserved() {
        let (content, _) = fixture::memory_store();
        let unencodable = Grimoire::new(
            fixture::identity_at(GRIMOIRE),
            giwri_domain::AuthorityContext::new(
                giwri_domain::ObservationTimestamp::new(
                    i64::MAX,
                    giwri_domain::ClockQuality::Unknown,
                ),
                fixture::authority().principal().clone(),
                fixture::authority().invocation().clone(),
                fixture::project(),
            ),
            None,
        );
        let fault = preserve_record(&content, &unencodable.into())
            .expect_err("a body with no canonical encoding is never preserved");
        assert!(matches!(fault, HistoryOperationError::History(_)));
        assert!(fault.to_string().contains("no exact canonical JSON number"));
        assert!(format!("{fault:?}").contains("History"));

        let as_error: &dyn std::error::Error = &fault;
        assert_ne!(as_error.to_string(), "");
    }

    /// Grimoire creation is the one atomic multi-record group: both records
    /// become visible together, or neither does.
    #[test]
    fn a_grimoire_and_its_initial_root_finalize_together_or_not_at_all() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let observer = Arc::new(RecordingDurability::aborting_at_registry(
            RegistryFailPoint::BeforeFinalizationBarrier,
        ));
        let interrupted =
            MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer.clone()));
        let mut history = HistoryClosure::new();

        let refused = establish_grimoire(
            &content,
            &interrupted,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, grimoire()),
        )
        .expect_err("the observer stops the group at its barrier");
        assert!(matches!(refused, HistoryOperationError::Storage(_)));
        assert!(
            !refused.to_string().is_empty(),
            "a storage rejection renders through the store's own taxonomy"
        );
        assert!(
            observer
                .registry_reached()
                .contains(&RegistryFailPoint::BeforeFinalizationBarrier)
        );

        // Reopening exposes neither record, and the domain state is untouched.
        assert!(interrupted.is_empty(), "an abandoned group leaves nothing");
        assert!(history.is_empty(), "and the history never absorbed it");
        assert!(
            load_history(&content, &interrupted)
                .expect("an empty authority namespace reads")
                .is_empty()
        );

        // Retried without the interruption, both records arrive together.
        let registry = MemoryRecordRegistry::new();
        let finalized = establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, grimoire()),
        )
        .expect("the group finalizes");
        assert_eq!(finalized.len(), 2, "one transaction, two admissions");
        assert_eq!(history.len(), 2);
        assert_eq!(
            load_history(&content, &registry).expect("reads"),
            history,
            "what the store holds is what the domain absorbed"
        );
        assert!(verify_history(&content, &registry).is_clean());
    }

    #[test]
    fn a_rootless_or_foreign_pair_is_refused_before_anything_is_preserved() {
        let (content, registry) = fixture::memory_store();
        let mut history = HistoryClosure::new();

        // The second record must be an affirmative Root: neither an Unresolved
        // revision nor one with asserted parents establishes a Grimoire.
        for rootless in [
            fixture::unresolved(D4, grimoire()),
            fixture::child(D5, grimoire(), &[D4]),
        ] {
            let location = rootless.id().to_string();
            let refused = establish_grimoire(
                &content,
                &registry,
                &mut history,
                fixture::grimoire(GRIMOIRE),
                rootless,
            )
            .expect_err("a rootless pair would finalize a Grimoire with no usable root");
            assert!(matches!(
                refused,
                HistoryOperationError::History(ref fault)
                    if fault.kind() == &HistoryErrorKind::EstablishmentRevisionNotOwnRoot
                        && fault.location() == location
            ));
            assert!(history.is_empty());
            assert!(registry.is_empty());
        }

        // A Root of a Grimoire this pair did not create is refused whether or
        // not the caller's history already holds that other Grimoire.
        let foreign = establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, fixture::identity_at(OTHER_GRIMOIRE)),
        )
        .expect_err("the root belongs to a Grimoire nobody established");
        assert!(matches!(
            foreign,
            HistoryOperationError::History(ref fault)
                if fault.kind() == &HistoryErrorKind::EstablishmentRevisionNotOwnRoot
        ));
        assert!(history.is_empty());
        assert!(registry.is_empty());

        history
            .absorb(fixture::grimoire(OTHER_GRIMOIRE).into())
            .expect("the other Grimoire is absorbed directly for this fixture");
        let held = establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, fixture::identity_at(OTHER_GRIMOIRE)),
        )
        .expect_err("the root would land under the other Grimoire this history holds");
        assert!(matches!(
            held,
            HistoryOperationError::History(ref fault)
                if fault.kind() == &HistoryErrorKind::EstablishmentRevisionNotOwnRoot
        ));
        assert_eq!(history.len(), 1, "the refusal changed nothing");
        assert!(registry.is_empty());

        // The Grimoire with its own affirmative Root is accepted.
        establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, grimoire()),
        )
        .expect("a Grimoire plus its own affirmative Root");
        assert_eq!(history.len(), 3);
        assert_eq!(registry.len(), 2);
    }

    /// A registry admission whose body was preserved under the wrong identity
    /// domain is refused by the one shared read, so the ordinary path and
    /// verification fail closed identically.
    #[test]
    fn an_admission_digested_in_the_wrong_domain_is_refused_on_read_and_verify() {
        let (content, registry) = fixture::memory_store();
        let record: HistoryRecord = fixture::grimoire(GRIMOIRE).into();
        let bytes = record.to_canonical_bytes().expect("encodes");
        let body = content
            .preserve(RitualRevision::DOMAIN, &bytes)
            .expect("the low-level store preserves under whichever domain it is told");
        let mut transaction = registry.begin().expect("opens");
        transaction.admit(record.id(), body).expect("admits");
        transaction.finalize().expect("finalizes");

        let refused = load_history(&content, &registry)
            .expect_err("a digest from the wrong domain never becomes history");
        assert!(matches!(
            refused,
            HistoryOperationError::History(ref fault)
                if fault.kind()
                    == &HistoryErrorKind::DigestDomainMismatch {
                        expected: Grimoire::DOMAIN,
                        found: RitualRevision::DOMAIN,
                    }
                    && fault.location() == record.id().to_string()
        ));

        let report = verify_history(&content, &registry);
        assert!(
            report.substrate().is_clean(),
            "the bytes verify under the digest that named them; the domain is the lie"
        );
        assert!(!report.is_clean());
        assert_eq!(report.records_decoded(), 0);
        assert_eq!(report.findings().len(), 1);
        assert_eq!(report.findings()[0].code(), "digest_domain_mismatch");
    }

    /// Verification walks past each independent fault and reports them all;
    /// the ordinary read keeps failing fast on the first.
    #[test]
    fn verification_accumulates_every_independent_semantic_fault() {
        let (content, registry) = fixture::memory_store();
        let mut history = HistoryClosure::new();
        for record in base() {
            record_observation(&content, &registry, &mut history, &record)
                .expect("the base history records");
        }
        // Two independent forgeries, admitted directly past the domain.
        for forged in [
            HistoryRecord::from(fixture::root(20, grimoire())),
            fixture::derivation(50, R1, R2).into(),
        ] {
            let body = preserve_record(&content, &forged).expect("preserves");
            let mut transaction = registry.begin().expect("opens");
            transaction.admit(forged.id(), body).expect("admits");
            transaction.finalize().expect("finalizes");
        }

        let report = verify_history(&content, &registry);
        assert!(report.substrate().is_clean());
        assert_eq!(report.records_decoded(), 9, "every body decoded");
        assert_eq!(
            report.findings().len(),
            2,
            "both independent faults are reported: {report}"
        );
        assert_eq!(
            report.findings()[0].kind(),
            &HistoryErrorKind::MultipleGrimoireRoots
        );
        assert_eq!(
            report.findings()[1].kind(),
            &HistoryErrorKind::DerivationWithinOneGrimoire
        );

        let read = load_history(&content, &registry).expect_err("an ordinary read fails fast");
        assert!(matches!(
            read,
            HistoryOperationError::History(ref first)
                if first.kind() == &HistoryErrorKind::MultipleGrimoireRoots
        ));
    }

    /// A body the decoder refuses does not erase the count of bodies that did
    /// decode.
    #[test]
    fn a_decode_fault_reports_the_records_that_did_decode() {
        let (content, registry) = fixture::memory_store();
        let mut history = HistoryClosure::new();
        for record in base() {
            record_observation(&content, &registry, &mut history, &record)
                .expect("the base history records");
        }
        let id = fixture::identity_at::<GrimoireId>(99).as_record_id();
        let body = content
            .preserve(Grimoire::DOMAIN, b"{}")
            .expect("preserves");
        let mut transaction = registry.begin().expect("opens");
        transaction.admit(id, body).expect("admits");
        transaction.finalize().expect("finalizes");

        let report = verify_history(&content, &registry);
        assert!(!report.is_clean());
        assert_eq!(
            report.records_decoded(),
            7,
            "the seven sound bodies decoded"
        );
        assert_eq!(report.findings().len(), 1);
        assert_eq!(report.findings()[0].code(), "missing_record_member");
    }

    /// Truthful partial completion: each of these is a complete, valid history.
    #[test]
    fn porcelain_partial_completion_is_a_valid_state_rather_than_corruption() {
        let (content, registry) = fixture::memory_store();
        let mut history = HistoryClosure::new();
        establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, grimoire()),
        )
        .expect("the Grimoire and its root");

        // A revision recorded with no advance after it.
        record_observation(
            &content,
            &registry,
            &mut history,
            &fixture::child(R2, grimoire(), &[R1]).into(),
        )
        .expect("a revision stands alone");
        assert!(history.revision(revision(R2)).is_some());

        // A Bloodline created with no selection.
        record_observation(
            &content,
            &registry,
            &mut history,
            &fixture::bloodline(STABLE, grimoire(), "stable").into(),
        )
        .expect("a Bloodline stands alone");
        assert_eq!(scion(&history, stable()), Selection::Unselected);

        // A tether recorded with no advance after it.
        record_observation(
            &content,
            &registry,
            &mut history,
            &fixture::unresolved(D4, grimoire()).into(),
        )
        .expect("an unresolved revision");
        record_observation(
            &content,
            &registry,
            &mut history,
            &fixture::tether(20, D4, &[R2]).into(),
        )
        .expect("a tether stands alone");
        assert_eq!(
            scion(&history, stable()),
            Selection::Unselected,
            "a tether never advances a Bloodline"
        );

        assert_eq!(history.len(), 6);
        assert_eq!(load_history(&content, &registry).expect("reads"), history);
        let report = verify_history(&content, &registry);
        assert!(report.is_clean(), "{report}");
        assert_eq!(report.records_decoded(), 6);
        assert_eq!(report.findings(), []);
        assert!(report.substrate().is_clean());
        assert!(report.to_string().contains("6 history records decoded"));
        assert!(format!("{report:?}").contains("HistoryVerificationReport"));
    }

    /// An observation refused by the shared path never reaches the store.
    #[test]
    fn a_refused_observation_is_never_preserved_or_admitted() {
        let (content, registry) = fixture::memory_store();
        let mut history = HistoryClosure::new();
        establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, grimoire()),
        )
        .expect("the Grimoire and its root");

        let refused = record_observation(
            &content,
            &registry,
            &mut history,
            &fixture::root(R2, grimoire()).into(),
        )
        .expect_err("a Grimoire has one affirmative Root");
        assert!(matches!(refused, HistoryOperationError::History(_)));
        assert_eq!(history.len(), 2);
        assert_eq!(registry.len(), 2);
        assert!(verify_history(&content, &registry).is_clean());
    }

    /// An observation whose *storage* failed never reaches the history either.
    ///
    /// The domain refusal above is the easy half. The dangerous half is a record
    /// the validator accepted and the substrate then could not make durable: a
    /// closure that kept it would go on validating later operations against a
    /// record the registry never admitted, and would report it as history on the
    /// next read.
    #[test]
    fn an_observation_whose_storage_failed_never_reaches_the_history() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::observed_by(giwri_store::DurabilityObservation::by(
            std::sync::Arc::new(StopAtFinalization),
        ));
        let mut history = HistoryClosure::new();
        history
            .absorb(fixture::grimoire(GRIMOIRE).into())
            .expect("the Grimoire is absorbed directly for this fixture");

        let refused = record_observation(
            &content,
            &registry,
            &mut history,
            &fixture::root(R1, grimoire()).into(),
        )
        .expect_err("the transaction is stopped at its finalization barrier");
        assert!(matches!(refused, HistoryOperationError::Storage(_)));
        assert_eq!(
            history.len(),
            1,
            "the history holds exactly what it held before the failed write"
        );
        assert!(history.revision(revision(R1)).is_none());
        assert_eq!(
            registry.len(),
            0,
            "and the registry admitted nothing either"
        );
    }

    /// An observer that stops every transaction at its finalization barrier,
    /// which is exactly what a crash there would leave.
    struct StopAtFinalization;

    impl giwri_store::DurabilityObserver for StopAtFinalization {
        fn reach_registry(&self, point: giwri_store::RegistryFailPoint) -> giwri_store::Continue {
            if point == giwri_store::RegistryFailPoint::BeforeFinalizationBarrier {
                giwri_store::Continue::Abort
            } else {
                giwri_store::Continue::Proceed
            }
        }
    }

    /// Verification consumes the same decoder and the same validator ordinary
    /// reads use, so a forged body fails closed there too.
    #[test]
    fn verification_reports_the_same_semantic_fault_a_read_would() {
        let (content, registry) = fixture::memory_store();
        let mut history = HistoryClosure::new();
        for record in base() {
            record_observation(&content, &registry, &mut history, &record)
                .expect("the base history records");
        }
        assert!(verify_history(&content, &registry).is_clean());

        // Admit a forged cross-Grimoire revision directly, past the domain.
        let (other_content, other_registry) = fixture::memory_store();
        let mut other = HistoryClosure::new();
        for record in base() {
            record_observation(&other_content, &other_registry, &mut other, &record)
                .expect("records");
        }
        let forged: HistoryRecord =
            fixture::child(21, fixture::identity_at(OTHER_GRIMOIRE), &[R1]).into();
        let body = preserve_record(&other_content, &forged).expect("preserves");
        let mut transaction = other_registry.begin().expect("opens");
        transaction.admit(forged.id(), body).expect("admits");
        transaction.finalize().expect("finalizes");

        let report = verify_history(&other_content, &other_registry);
        assert!(
            report.substrate().is_clean(),
            "the bytes are perfectly sound; the history is not"
        );
        assert!(!report.is_clean());
        assert_eq!(report.findings().len(), 1);
        assert!(matches!(
            report.findings()[0].kind(),
            HistoryErrorKind::UnknownReferent(_)
        ));
        assert!(report.to_string().contains("FAULT"));

        // And the ordinary read refuses identically.
        let read = load_history(&other_content, &other_registry)
            .expect_err("a read fails closed on the same fault");
        assert!(matches!(read, HistoryOperationError::History(_)));
    }

    /// A fork is admitted, preserved, read, and verified through exactly the
    /// same dispatch as every other family.
    #[test]
    fn a_fork_travels_the_same_preserve_admit_read_verify_path() {
        let (content, registry) = fixture::memory_store();
        let mut history = HistoryClosure::new();
        establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(GRIMOIRE),
            fixture::root(R1, grimoire()),
        )
        .expect("the source Grimoire");
        establish_grimoire(
            &content,
            &registry,
            &mut history,
            fixture::grimoire(OTHER_GRIMOIRE),
            fixture::root(20, fixture::identity_at(OTHER_GRIMOIRE)),
        )
        .expect("the destination Grimoire");

        let fork: HistoryRecord = fixture::derivation(50, R1, 20).into();
        assert_eq!(fork.digest_domain(), GrimoireDerivation::DOMAIN);
        let bytes = fork.to_canonical_bytes().expect("encodes");
        assert_eq!(
            HistoryRecord::decode(fork.id(), &bytes).expect("reads back"),
            fork
        );

        record_observation(&content, &registry, &mut history, &fork).expect("records");
        assert!(history.derivation(fixture::identity_at(50)).is_some());
        assert_eq!(load_history(&content, &registry).expect("reads"), history);
        let report = verify_history(&content, &registry);
        assert!(report.is_clean(), "{report}");
        assert_eq!(report.records_decoded(), 5);
    }

    /// A body the content store cannot provide is the substrate walk's finding.
    /// The history walk does not restate it as a second, differently-worded
    /// fault.
    #[test]
    fn a_body_the_substrate_cannot_provide_is_reported_once_by_the_substrate() {
        let (elsewhere, _) = fixture::memory_store();
        let (content, registry) = fixture::memory_store();

        // A record whose Preserve landed in a different universe of content.
        let record: HistoryRecord = fixture::grimoire(GRIMOIRE).into();
        let body = preserve_record(&elsewhere, &record).expect("preserves elsewhere");
        let mut transaction = registry.begin().expect("opens");
        transaction.admit(record.id(), body).expect("admits");
        transaction.finalize().expect("finalizes");

        let report = verify_history(&content, &registry);
        assert!(!report.substrate().is_clean());
        assert_eq!(report.substrate().findings().len(), 1);
        assert!(
            report.findings().is_empty(),
            "the semantic walk adds no second wording for a storage fault"
        );
        assert_eq!(report.records_decoded(), 0);
        assert!(!report.is_clean());

        let read =
            load_history(&content, &registry).expect_err("an ordinary read cannot answer either");
        assert!(matches!(read, HistoryOperationError::Storage(_)));
        assert!(read.to_string().contains("content"));
    }

    #[test]
    fn a_body_the_decoder_refuses_is_a_verification_finding_not_a_clean_report() {
        let (content, registry) = fixture::memory_store();
        let id = fixture::identity_at::<GrimoireId>(GRIMOIRE).as_record_id();
        let body = content
            .preserve(Grimoire::DOMAIN, b"{}")
            .expect("preserves");
        let mut transaction = registry.begin().expect("opens");
        transaction.admit(id, body).expect("admits");
        transaction.finalize().expect("finalizes");

        let report = verify_history(&content, &registry);
        assert!(report.substrate().is_clean());
        assert!(!report.is_clean());
        assert_eq!(report.records_decoded(), 0);
        assert_eq!(report.findings().len(), 1);
        assert_eq!(report.findings()[0].code(), "missing_record_member");
    }
}
