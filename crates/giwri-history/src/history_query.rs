//! Derived history predicates. Nothing here is persisted.
//!
//! > **Persist authority decisions, not every derived classification those
//! > decisions make possible.**
//!
//! Effective ancestry, tetheredness, and Scion are all queries over immutable
//! authority observations. `history-authority-record-shape-sketch.md` §15 lists
//! the records this crate therefore does not have: no `ScionRecord`, no
//! `CurrentBloodlineHead`, no `BloodlineInclusion`, no `RitualRevision.tethered`
//! flag, no `UntetheredComponentId`, no per-revision membership set. An
//! implementation index may materialize any of them for speed, but none of them
//! acquires authority by being convenient.
//!
//! Two of these queries can answer "the history does not resolve this", and both
//! answers are valid preserved state rather than corruption: a Bloodline with
//! rival Scion claimants, and a Grimoire holding several same-name Bloodlines
//! after convergence. Neither is settled here by recency, arrival order, or UUID
//! ordering.

use crate::advance::BloodlineAdvance;
use crate::history_error::{HistoryError, HistoryErrorKind, HistoryResult};
use crate::history_validation::HistoryClosure;
use crate::record_body::{
    BloodlineAdvanceId, BloodlineId, GrimoireId, HistoryName, RitualRevisionId,
};
use std::collections::BTreeSet;

/// What a named Bloodline's advancement history resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// The Bloodline exists and has never recorded a selection. A Bloodline may
    /// validly exist before any selection is recorded.
    Unselected,
    /// One maximal advance, and therefore one Scion.
    Scion(RitualRevisionId),
    /// Several rival maximal advances, in canonical order. Valid divergent
    /// authority state, not corruption.
    Rival(Vec<RitualRevisionId>),
}

impl Selection {
    /// The one revision this Bloodline resolves to for ordinary invocation.
    ///
    /// # Errors
    ///
    /// Returns [`HistoryErrorKind::DivergentBloodline`] when the Bloodline has
    /// rival Scion claimants, which must be settled by an explicit
    /// reconciliation selection rather than by this layer choosing one.
    pub fn resolved(&self, location: impl Into<String>) -> HistoryResult<Option<RitualRevisionId>> {
        match self {
            Self::Unselected => Ok(None),
            Self::Scion(revision) => Ok(Some(*revision)),
            Self::Rival(_) => Err(HistoryError::new(
                location,
                HistoryErrorKind::DivergentBloodline,
            )),
        }
    }

    /// The revisions this Bloodline's maximal advancement frontier selects:
    /// none, one, or several rivals.
    #[must_use]
    pub fn claimants(&self) -> Vec<RitualRevisionId> {
        match self {
            Self::Unselected => Vec::new(),
            Self::Scion(revision) => vec![*revision],
            Self::Rival(claimants) => claimants.clone(),
        }
    }
}

/// The authoritative parents of one revision:
///
/// ```text
/// effective_parents(R)
///     = intrinsic Parents(R)
///       union
///       all explicitly asserted TetherResolution parent edges for R
/// ```
///
/// Multiple tethers targeting one revision compose monotonically by set union. A
/// second independently asserted parent does not make the revision untethered
/// again and needs no reconciliation-of-reconciliation layer.
#[must_use]
pub fn effective_parents(
    closure: &HistoryClosure,
    revision: RitualRevisionId,
) -> Vec<RitualRevisionId> {
    let mut parents: BTreeSet<RitualRevisionId> = BTreeSet::new();
    if let Some(record) = closure.revision(revision) {
        parents.extend(record.ancestry().intrinsic_parents().iter().copied());
    }
    for tether in closure.tethers_of(revision) {
        parents.extend(tether.parents().iter().copied());
    }
    parents.into_iter().collect()
}

/// Whether a revision has authoritative placement in its Grimoire's
/// root-connected ancestry:
///
/// ```text
/// tethered(R)
///     = R is the affirmative Grimoire Root
///       or
///       R has authoritative root-connected ancestry through effective_parents
/// ```
///
/// A revision this history does not hold is not tethered, because missing local
/// ancestry data is a storage fact and untethered ancestry is a historical one:
/// the caller that needs to tell them apart asks whether the revision is present
/// at all.
#[must_use]
pub fn tethered(closure: &HistoryClosure, revision: RitualRevisionId) -> bool {
    let mut visited = BTreeSet::new();
    let mut pending = vec![revision];
    while let Some(current) = pending.pop() {
        if !visited.insert(current) {
            continue;
        }
        // A parent this history does not hold contributes no ancestry: missing
        // local data is a storage fact, not a historical one.
        if let Some(record) = closure.revision(current) {
            if record.is_root() {
                return true;
            }
            pending.extend(effective_parents(closure, current));
        }
    }
    false
}

/// Whether `descendant` reaches `ancestor` through effective ancestry. A
/// revision does not descend from itself.
#[must_use]
pub fn descends_from(
    closure: &HistoryClosure,
    descendant: RitualRevisionId,
    ancestor: RitualRevisionId,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut pending = effective_parents(closure, descendant);
    while let Some(current) = pending.pop() {
        if current == ancestor {
            return true;
        }
        if visited.insert(current) {
            pending.extend(effective_parents(closure, current));
        }
    }
    false
}

/// The maximal advancement frontier of one Bloodline: every advance no other
/// advance of that Bloodline observed.
///
/// This is what makes selection immune to recency. An advance is superseded only
/// by an advance that explicitly observed it, never by one that merely arrived
/// later or carries a larger UUID.
#[must_use]
pub fn advance_frontier(
    closure: &HistoryClosure,
    bloodline: BloodlineId,
) -> Vec<BloodlineAdvanceId> {
    let mine: Vec<&BloodlineAdvance> = closure.advances_of(bloodline);
    let observed: BTreeSet<BloodlineAdvanceId> = mine
        .iter()
        .flat_map(|advance| advance.observed_frontier().as_slice().iter().copied())
        .collect();
    mine.iter()
        .map(|advance| advance.id())
        .filter(|id| !observed.contains(id))
        .collect()
}

/// The revisions the maximal advancement frontier selects, in canonical order.
///
/// Two rival advances that happen to select the same revision yield one
/// claimant: the frontier is divergent in its selection *events*, but there is
/// no disagreement about which revision is selected.
#[must_use]
pub fn scion_claimants(closure: &HistoryClosure, bloodline: BloodlineId) -> Vec<RitualRevisionId> {
    let claimants: BTreeSet<RitualRevisionId> = advance_frontier(closure, bloodline)
        .into_iter()
        .filter_map(|id| closure.advance(id).map(BloodlineAdvance::target))
        .collect();
    claimants.into_iter().collect()
}

/// The Scion of one Bloodline, derived from its immutable advancement history.
///
/// ```text
/// scion(B)
///     = target of the unique maximal resolved BloodlineAdvance frontier
/// ```
#[must_use]
pub fn scion(closure: &HistoryClosure, bloodline: BloodlineId) -> Selection {
    let mut claimants = scion_claimants(closure, bloodline);
    match claimants.len() {
        0 => Selection::Unselected,
        1 => Selection::Scion(claimants.swap_remove(0)),
        _ => Selection::Rival(claimants),
    }
}

/// Resolves a Bloodline name inside one Grimoire.
///
/// # Errors
///
/// Returns [`HistoryErrorKind::MalformedName`] when the lookup string is not
/// recordable name text — no recorded Bloodline can carry such a name, and
/// refusing it first keeps it out of error data —
/// [`HistoryErrorKind::UnknownBloodlineName`] when the Grimoire
/// maintains no Bloodline of that name, and
/// [`HistoryErrorKind::AmbiguousBloodlineName`] when convergence has left it
/// maintaining several. Both colliding Bloodlines stay valid and their
/// identities stay authoritative; a name-based operation reports the ambiguity
/// and requires identity-based disambiguation.
pub fn bloodline_by_name(
    closure: &HistoryClosure,
    grimoire: GrimoireId,
    name: &str,
) -> HistoryResult<BloodlineId> {
    let name = HistoryName::new(grimoire.to_string(), name)?;
    let mut matching: Vec<BloodlineId> = closure
        .bloodlines_of(grimoire)
        .into_iter()
        .filter(|bloodline| bloodline.name() == &name)
        .map(crate::bloodline::Bloodline::id)
        .collect();
    matching.sort_unstable();
    let location = format!("{grimoire}:{name}");
    match matching.len() {
        0 => Err(HistoryError::new(
            location,
            HistoryErrorKind::UnknownBloodlineName(name.as_str().to_owned()),
        )),
        1 => Ok(matching.swap_remove(0)),
        _ => Err(HistoryError::new(
            location,
            HistoryErrorKind::AmbiguousBloodlineName(name.as_str().to_owned()),
        )),
    }
}

/// The affirmative Root of one Grimoire, where this history holds it.
///
/// Root authority lives only on the revision; the Grimoire record has no root
/// pointer to consult, so this is a query rather than a field read.
#[must_use]
pub fn grimoire_root(closure: &HistoryClosure, grimoire: GrimoireId) -> Option<RitualRevisionId> {
    closure
        .revisions_of(grimoire)
        .into_iter()
        .find(|revision| revision.is_root())
        .map(crate::ritual_revision::RitualRevision::id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_error::HistoryErrorKind;
    use crate::history_fixture as fixture;
    use crate::history_validation::HistoryRecord;

    const GRIMOIRE: u64 = 1;
    const R1: u64 = 10;
    const R2: u64 = 11;
    const R3: u64 = 12;
    const D4: u64 = 13;
    const D5: u64 = 14;
    const STABLE: u64 = 30;
    const T1: u64 = 20;
    const A1: u64 = 40;
    const A2: u64 = 41;
    const A3: u64 = 42;

    fn grimoire() -> GrimoireId {
        fixture::identity_at(GRIMOIRE)
    }

    fn stable() -> BloodlineId {
        fixture::identity_at(STABLE)
    }

    fn revision(index: u64) -> RitualRevisionId {
        fixture::identity_at(index)
    }

    /// The revision and selection authority of the sketch's §14 whole-model
    /// example, before the tether.
    fn whole_model() -> Vec<HistoryRecord> {
        let grimoire = grimoire();
        vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            fixture::child(R2, grimoire, &[R1]).into(),
            fixture::child(R3, grimoire, &[R2]).into(),
            fixture::unresolved(D4, grimoire).into(),
            fixture::child(D5, grimoire, &[D4]).into(),
            fixture::bloodline(STABLE, grimoire, "stable").into(),
            fixture::advance(A1, stable(), R1, &[]).into(),
            fixture::advance(A2, stable(), R3, &[A1]).into(),
        ]
    }

    fn assembled(records: Vec<HistoryRecord>) -> HistoryClosure {
        HistoryClosure::assemble(records).expect("the history is sound")
    }

    /// `docs/history-authority-record-shape-sketch.md` §14, end to end: the
    /// derived states it documents, at each of the three stages it documents
    /// them.
    #[test]
    fn the_whole_model_example_derives_exactly_the_states_the_sketch_documents() {
        let mut records = whole_model();
        let closure = assembled(records.clone());

        // Revision authority: R1 is the affirmative Root; D4's placement is
        // unresolved and D5 inherits that.
        assert_eq!(grimoire_root(&closure, grimoire()), Some(revision(R1)));
        for reachable in [R1, R2, R3] {
            assert!(tethered(&closure, revision(reachable)), "R{reachable}");
        }
        for unreachable in [D4, D5] {
            assert!(!tethered(&closure, revision(unreachable)), "D{unreachable}");
        }
        assert_eq!(effective_parents(&closure, revision(D4)), Vec::new());
        assert_eq!(
            effective_parents(&closure, revision(D5)),
            vec![revision(D4)]
        );

        // Derived Scion: R3.
        assert_eq!(scion(&closure, stable()), Selection::Scion(revision(R3)));
        assert_eq!(scion_claimants(&closure, stable()), vec![revision(R3)]);
        assert_eq!(
            advance_frontier(&closure, stable()),
            vec![fixture::identity_at::<BloodlineAdvanceId>(A2)],
            "A1 is superseded because A2 observed it, not because A2 is newer"
        );

        // Later: TetherResolution T1 with subject D4 and parents [R3].
        records.push(fixture::tether(T1, D4, &[R3]).into());
        let tethered_closure = assembled(records.clone());

        // The effective revision DAG is now R1 -> R2 -> R3 -> D4 -> D5.
        assert_eq!(
            effective_parents(&tethered_closure, revision(D4)),
            vec![revision(R3)]
        );
        for reachable in [R1, R2, R3, D4, D5] {
            assert!(tethered(&tethered_closure, revision(reachable)));
        }
        assert!(descends_from(&tethered_closure, revision(D5), revision(R1)));

        // Bloodline B still resolves to R3. Tethering changed ancestry, not
        // selection.
        assert_eq!(
            scion(&tethered_closure, stable()),
            Selection::Scion(revision(R3)),
            "a tether never advances a Bloodline or moves a Scion"
        );

        // A successful T1 with no A3 is complete and valid history.
        assert!(
            tethered_closure
                .tethers_of(revision(D4))
                .first()
                .is_some_and(|tether| tether.parents() == [revision(R3)])
        );

        // Only an explicit advance moves the Scion to D5.
        records.push(fixture::advance(A3, stable(), D5, &[A2]).into());
        let advanced = assembled(records);
        assert_eq!(scion(&advanced, stable()), Selection::Scion(revision(D5)));

        // The ancestry explains the descent; no B-membership fact is persisted
        // on D4 or D5.
        assert!(descends_from(&advanced, revision(D5), revision(R3)));
        assert_eq!(advanced.advances_of(stable()).len(), 3);
    }

    #[test]
    fn derivation_links_for_a_revision_are_complete_and_identity_ordered() {
        use crate::GrimoireDerivationId;

        let first_grimoire = fixture::identity_at::<GrimoireId>(1);
        let second_grimoire = fixture::identity_at::<GrimoireId>(2);
        let third_grimoire = fixture::identity_at::<GrimoireId>(3);
        let source = revision(10);
        let second_root = revision(20);
        let third_root = revision(30);
        let closure = assembled(vec![
            fixture::grimoire(1).into(),
            fixture::root(10, first_grimoire).into(),
            fixture::grimoire(2).into(),
            fixture::root(20, second_grimoire).into(),
            fixture::grimoire(3).into(),
            fixture::root(30, third_grimoire).into(),
            fixture::derivation(51, 10, 30).into(),
            fixture::derivation(50, 10, 20).into(),
        ]);

        let links = closure.derivations_touching_revision(source);
        assert_eq!(
            links.iter().map(|link| link.id()).collect::<Vec<_>>(),
            vec![
                fixture::identity_at::<GrimoireDerivationId>(50),
                fixture::identity_at::<GrimoireDerivationId>(51),
            ]
        );
        assert_eq!(
            closure
                .derivations_touching_revision(second_root)
                .iter()
                .map(|link| link.destination_root())
                .collect::<Vec<_>>(),
            vec![second_root]
        );
        assert_eq!(
            closure.derivations_touching_revision(revision(999)),
            Vec::<&crate::derivation::GrimoireDerivation>::new()
        );
        assert_eq!(third_root, fixture::identity_at::<RitualRevisionId>(30));
    }

    #[test]
    fn effective_parents_compose_every_tether_by_set_union() {
        let grimoire = grimoire();
        let mut records = whole_model();
        // Two replicas independently knew different true parents for D4.
        records.push(fixture::tether(T1, D4, &[R3]).into());
        records.push(fixture::tether(21, D4, &[R2]).into());
        let closure = assembled(records);

        assert_eq!(
            effective_parents(&closure, revision(D4)),
            vec![revision(R2), revision(R3)],
            "independently asserted parents compose as reticulate ancestry"
        );
        assert_eq!(closure.tethers_of(revision(D4)).len(), 2);
        assert!(tethered(&closure, revision(D4)));

        // A revision with intrinsic parents and no tether reports its intrinsic
        // parents, and a revision this history does not hold reports none.
        assert_eq!(
            effective_parents(&closure, revision(R2)),
            vec![revision(R1)]
        );
        assert_eq!(
            effective_parents(&closure, fixture::identity_at(999)),
            Vec::new()
        );
        assert!(!tethered(&closure, fixture::identity_at(999)));
        assert!(closure.grimoire(grimoire).is_some());
    }

    #[test]
    fn a_revision_never_descends_from_itself_or_from_an_unrelated_sibling() {
        let grimoire = grimoire();
        let closure = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            fixture::child(R2, grimoire, &[R1]).into(),
            fixture::child(R3, grimoire, &[R1]).into(),
        ]);

        assert!(descends_from(&closure, revision(R2), revision(R1)));
        assert!(!descends_from(&closure, revision(R1), revision(R2)));
        assert!(!descends_from(&closure, revision(R2), revision(R2)));
        assert!(!descends_from(&closure, revision(R2), revision(R3)));
    }

    /// Concurrent advances from one observed frontier are rival claimants, and
    /// nothing settles them by recency.
    #[test]
    fn rival_advances_are_reported_as_claimants_rather_than_collapsed() {
        let grimoire = grimoire();
        let mut records = whole_model();
        records.push(fixture::tether(T1, D4, &[R3]).into());
        // Two legitimate advances, each observing only A2.
        records.push(fixture::advance(A3, stable(), D5, &[A2]).into());
        records.push(fixture::advance(43, stable(), D4, &[A2]).into());
        let closure = assembled(records.clone());

        let divergent = scion(&closure, stable());
        assert_eq!(
            divergent,
            Selection::Rival(vec![revision(D4), revision(D5)])
        );
        assert_eq!(divergent.claimants(), vec![revision(D4), revision(D5)]);
        assert_eq!(
            scion_claimants(&closure, stable()),
            vec![revision(D4), revision(D5)]
        );
        let refused = divergent
            .resolved("bloodline:stable")
            .expect_err("a divergent Bloodline does not resolve for invocation");
        assert_eq!(refused.kind(), &HistoryErrorKind::DivergentBloodline);
        assert_eq!(refused.location(), "bloodline:stable");

        // Reconciliation observes the entire rival frontier and settles it.
        records.push(fixture::advance(44, stable(), D5, &[A3, 43]).into());
        let reconciled = assembled(records);
        let settled = scion(&reconciled, stable());
        assert_eq!(settled, Selection::Scion(revision(D5)));
        assert_eq!(
            settled.resolved("bloodline:stable").expect("resolved"),
            Some(revision(D5))
        );
        assert!(reconciled.bloodline(stable()).is_some());
        assert_eq!(grimoire, reconciled.bloodlines_of(grimoire)[0].grimoire());
    }

    /// Two rival advances that happen to select the same revision are divergent
    /// selection events with no disagreement about the selected revision.
    #[test]
    fn rival_advances_onto_one_revision_resolve_to_that_revision() {
        let mut records = whole_model();
        records.push(fixture::advance(A3, stable(), R3, &[A2]).into());
        records.push(fixture::advance(43, stable(), R3, &[A2]).into());
        let closure = assembled(records);

        assert_eq!(advance_frontier(&closure, stable()).len(), 2);
        assert_eq!(scion(&closure, stable()), Selection::Scion(revision(R3)));
    }

    /// A Bloodline may exist before any selection is recorded, which is a valid
    /// state rather than a partial one.
    #[test]
    fn a_bloodline_with_no_selection_is_unselected_rather_than_broken() {
        let grimoire = grimoire();
        let closure = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            fixture::bloodline(STABLE, grimoire, "stable").into(),
        ]);

        let selection = scion(&closure, stable());
        assert_eq!(selection, Selection::Unselected);
        assert_eq!(selection.claimants(), [] as [RitualRevisionId; 0]);
        assert_eq!(selection.resolved("b").expect("no divergence"), None);
        assert_eq!(
            advance_frontier(&closure, stable()),
            [] as [BloodlineAdvanceId; 0]
        );
        assert_eq!(
            scion_claimants(&closure, stable()),
            [] as [RitualRevisionId; 0]
        );
    }

    #[test]
    fn a_same_name_bloodline_after_convergence_is_ambiguous_rather_than_resolved() {
        let grimoire = grimoire();
        let one = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            fixture::bloodline(STABLE, grimoire, "stable").into(),
        ]);
        assert_eq!(
            bloodline_by_name(&one, grimoire, "stable").expect("one Bloodline of that name"),
            stable()
        );

        // A second replica independently created its own "stable".
        let both = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            fixture::bloodline(STABLE, grimoire, "stable").into(),
            fixture::bloodline(31, grimoire, "stable").into(),
        ]);
        let ambiguous = bloodline_by_name(&both, grimoire, "stable")
            .expect_err("the name no longer identifies one Bloodline");
        assert_eq!(
            ambiguous.kind(),
            &HistoryErrorKind::AmbiguousBloodlineName("stable".to_owned())
        );
        assert_eq!(ambiguous.location(), format!("{grimoire}:stable"));
        assert_eq!(
            both.bloodlines_of(grimoire).len(),
            2,
            "both Bloodlines remain valid and authoritative"
        );

        let unknown = bloodline_by_name(&both, grimoire, "experiment")
            .expect_err("no Bloodline of that name");
        assert_eq!(
            unknown.kind(),
            &HistoryErrorKind::UnknownBloodlineName("experiment".to_owned())
        );
    }

    /// A lookup string is held to the same rules as a recorded name before it
    /// is searched for, so a control character never enters error data.
    #[test]
    fn a_lookup_name_is_validated_before_it_can_enter_error_data() {
        let grimoire = grimoire();
        let closure = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            fixture::bloodline(STABLE, grimoire, "stable").into(),
        ]);

        for control in ["sta\nble", "sta\tble"] {
            let refused = bloodline_by_name(&closure, grimoire, control)
                .expect_err("a control character is refused before the search");
            assert_eq!(refused.location(), grimoire.to_string());
            assert_eq!(
                refused.kind(),
                &HistoryErrorKind::MalformedName(
                    "it must not carry a control character".to_owned()
                ),
                "for {control:?}"
            );
        }

        // A recordable but absent name still reports itself as unknown.
        let unknown =
            bloodline_by_name(&closure, grimoire, "absent").expect_err("no Bloodline of that name");
        assert_eq!(
            unknown.kind(),
            &HistoryErrorKind::UnknownBloodlineName("absent".to_owned())
        );
        assert_eq!(unknown.location(), format!("{grimoire}:absent"));
    }

    /// A revision reachable by two paths is visited once, and a resolved
    /// selection reports its one claimant.
    #[test]
    fn reticulate_ancestry_is_walked_once_and_a_scion_names_one_claimant() {
        let grimoire = grimoire();
        let closure = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            fixture::child(R2, grimoire, &[R1]).into(),
            fixture::child(R3, grimoire, &[R1]).into(),
            // R4 descends from both sides, so R1 is reachable by two paths.
            fixture::child(D4, grimoire, &[R2, R3]).into(),
            fixture::bloodline(STABLE, grimoire, "stable").into(),
            fixture::advance(A1, stable(), D4, &[]).into(),
        ]);

        assert_eq!(
            effective_parents(&closure, revision(D4)),
            vec![revision(R2), revision(R3)]
        );
        assert!(tethered(&closure, revision(D4)));
        assert!(descends_from(&closure, revision(D4), revision(R1)));

        let selection = scion(&closure, stable());
        assert_eq!(selection, Selection::Scion(revision(D4)));
        assert_eq!(selection.claimants(), vec![revision(D4)]);
    }

    /// An untethered component may have reticulate internal ancestry of its
    /// own. Walking it reaches the same revision by two paths and still
    /// terminates, reporting the truthful answer: not root-connected.
    #[test]
    fn a_reticulate_untethered_component_terminates_and_stays_untethered() {
        let grimoire = grimoire();
        let closure = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::root(R1, grimoire).into(),
            // D5 is the component's unresolved attachment boundary; its
            // interior uses ordinary Parents.
            fixture::unresolved(D5, grimoire).into(),
            fixture::child(R2, grimoire, &[D5]).into(),
            fixture::child(R3, grimoire, &[D5]).into(),
            fixture::child(D4, grimoire, &[R2, R3]).into(),
        ]);

        assert!(tethered(&closure, revision(R1)));
        for inside in [D4, D5, R2, R3] {
            assert!(
                !tethered(&closure, revision(inside)),
                "the component is not root-connected: {inside}"
            );
        }
        assert!(descends_from(&closure, revision(D4), revision(D5)));
        assert!(!descends_from(&closure, revision(D4), revision(R1)));
    }

    #[test]
    fn a_grimoire_with_no_root_reports_none_rather_than_guessing_one() {
        let grimoire = grimoire();
        let closure = assembled(vec![
            fixture::grimoire(GRIMOIRE).into(),
            fixture::unresolved(D4, grimoire).into(),
        ]);

        assert_eq!(grimoire_root(&closure, grimoire), None);
        assert!(!tethered(&closure, revision(D4)));
        assert_eq!(closure.revisions_of(grimoire).len(), 1);
    }
}
