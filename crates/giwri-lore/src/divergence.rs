//! Two-level comparison of a working definition against the `RitualRevision` its
//! Bloodline nominates.
//!
//! The document snapshot and the per-domain normalized identities are
//! different identity roles, so divergence has two levels by construction and
//! never one:
//!
//! - the working text digests to the Scion's snapshot: the file is **clean**;
//! - the snapshot differs but every normalized domain identity matches: the
//!   file is **textually diverged and semantically identical** — a comment, a
//!   reflowed table, a reordered key. There is nothing to reconcile;
//! - a normalized domain identity differs: the file carries **unrecorded
//!   workflow changes**, and the domains that changed are named.
//!
//! A domain that is absent has no identity, and absence is not an empty
//! record: adding or removing a `[fault_overlay]` or `[metadata]` domain is a
//! change of that domain's identity, not a change of nothing.
//!
//! # Why a Bloodline may have nothing to diverge from
//!
//! In the M1 store a tracked Ritual always had exactly one head, so status had
//! exactly two answers. Selection is now derived from immutable
//! `BloodlineAdvance` history, which resolves to *three* states, and two of them
//! are valid preserved history rather than errors: a Bloodline that has recorded
//! no selection yet, and one whose succession diverged into rival Scion
//! claimants. Neither has one revision to compare a working file against, so
//! neither is squeezed into a `Divergence` — [`RitualStatus`] reports them as
//! what they are.

use giwri_domain::ContentDigest;
use giwri_history::{BloodlineId, GrimoireId, RitualRevision, RitualRevisionId};
use giwri_ritual::DocumentIdentity;
use std::fmt;

/// One independently normalized semantic domain of a Ritual root document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DivergedDomain {
    /// The `[ritual]` domain: the workflow itself.
    Ritual,
    /// The `[fault_overlay]` domain.
    FaultOverlay,
    /// The `[metadata]` domain: descriptive run metadata.
    RunMetadata,
}

impl DivergedDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ritual => "ritual",
            Self::FaultOverlay => "fault_overlay",
            Self::RunMetadata => "run_metadata",
        }
    }
}

impl fmt::Display for DivergedDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How a working definition stands against the revision its Bloodline selects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Divergence {
    /// The working bytes are the selected bytes.
    Clean,
    /// The bytes changed; no domain's content identity did.
    TextuallyDiverged,
    /// At least one domain's content identity changed: unrecorded workflow
    /// changes, never silently invented ancestry. The list is non-empty.
    SemanticallyDiverged(Vec<DivergedDomain>),
}

impl Divergence {
    /// Compares a working document's identities against one `RitualRevision`.
    #[must_use]
    pub fn between(scion: &RitualRevision, working: &DocumentIdentity) -> Self {
        let normalized = scion.normalized();
        let mut domains = Vec::new();
        if normalized.ritual() != working.normalized_definition() {
            domains.push(DivergedDomain::Ritual);
        }
        if normalized.fault_overlay() != working.normalized_fault_overlay() {
            domains.push(DivergedDomain::FaultOverlay);
        }
        if normalized.run_metadata() != working.normalized_run_metadata() {
            domains.push(DivergedDomain::RunMetadata);
        }
        if !domains.is_empty() {
            return Self::SemanticallyDiverged(domains);
        }
        if scion.document_snapshot() == working.definition_text() {
            Self::Clean
        } else {
            Self::TextuallyDiverged
        }
    }

    /// Whether the working bytes are exactly the selected bytes.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        matches!(self, Self::Clean)
    }

    /// The domains whose content identity changed, empty unless the working
    /// definition carries unrecorded workflow changes.
    #[must_use]
    pub fn diverged_domains(&self) -> &[DivergedDomain] {
        match self {
            Self::Clean | Self::TextuallyDiverged => &[],
            Self::SemanticallyDiverged(domains) => domains,
        }
    }
}

/// The durable identities a project binding resolved to.
///
/// A project *consumes* a Grimoire rather than owning it, so this is what the
/// configuration alias resolved to and never a record of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundRitual {
    /// The `[ritual.<alias>]` table the binding came from.
    pub alias: String,
    /// The Grimoire this project consumes at this path.
    pub grimoire: GrimoireId,
    /// The maintained continuation ordinary operations select through.
    pub bloodline: BloodlineId,
}

/// What the history knows about one working definition.
///
/// Each variant is a complete, valid state. In particular
/// [`Self::Unselected`] and [`Self::RivalScions`] are preserved history rather
/// than corruption: a Bloodline may validly exist before any selection, and
/// concurrent advancement legitimately produces rival claimants that only an
/// explicit reconciliation may settle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RitualStatus {
    /// No project binding tracks this path.
    Untracked {
        /// Every recorded revision whose exact authored bytes equal these
        /// bytes. These are content-correspondence candidates only: equality
        /// proves neither historical origin nor ancestry.
        content_matches: Vec<RitualRevisionId>,
        /// The working definition's own snapshot identity, whether or not the
        /// history holds any equal-content observations.
        definition_text: ContentDigest,
    },
    /// A binding tracks this path and its Bloodline nominates one Scion.
    Tracked {
        bound: BoundRitual,
        /// The Scion this divergence was taken against.
        scion: Box<RitualRevision>,
        divergence: Divergence,
        /// The normalization schema of the working definition. When it is
        /// not the Scion's, the file is on another authored schema than the
        /// revision it would advance from: a lineage may span that change,
        /// and the divergence is then necessarily semantic, because
        /// normalized identities are schema-scoped.
        working_schema: &'static str,
    },
    /// A binding tracks this path and its Bloodline has recorded no selection.
    Unselected {
        bound: BoundRitual,
        definition_text: ContentDigest,
    },
    /// A binding tracks this path and its Bloodline's succession diverged.
    ///
    /// > The bloodline has rival scions. Its succession must be settled before
    /// > invocation.
    RivalScions {
        bound: BoundRitual,
        /// The rival claimants, in canonical order.
        claimants: Vec<RitualRevisionId>,
    },
}

impl RitualStatus {
    /// The binding this status resolved, absent when no binding tracks the path.
    #[must_use]
    pub const fn bound(&self) -> Option<&BoundRitual> {
        match self {
            Self::Tracked { bound, .. }
            | Self::Unselected { bound, .. }
            | Self::RivalScions { bound, .. } => Some(bound),
            Self::Untracked { .. } => None,
        }
    }

    /// The revision this status was taken against, absent unless the Bloodline
    /// resolved to exactly one.
    #[must_use]
    pub const fn scion(&self) -> Option<&RitualRevision> {
        match self {
            Self::Tracked { scion, .. } => Some(scion),
            Self::Untracked { .. } | Self::Unselected { .. } | Self::RivalScions { .. } => None,
        }
    }

    /// How the working definition stands against the Scion, absent unless there
    /// was one Scion to stand against.
    #[must_use]
    pub const fn divergence(&self) -> Option<&Divergence> {
        match self {
            Self::Tracked { divergence, .. } => Some(divergence),
            Self::Untracked { .. } | Self::Unselected { .. } | Self::RivalScions { .. } => None,
        }
    }

    /// The rival Scion claimants, empty unless the succession diverged.
    #[must_use]
    pub fn claimants(&self) -> &[RitualRevisionId] {
        match self {
            Self::RivalScions { claimants, .. } => claimants,
            Self::Untracked { .. } | Self::Tracked { .. } | Self::Unselected { .. } => &[],
        }
    }

    /// Revision observations carrying exactly these authored bytes, empty for a
    /// bound path. Correspondence only: equality proves neither origin nor
    /// ancestry.
    #[must_use]
    pub fn content_matches(&self) -> &[RitualRevisionId] {
        match self {
            Self::Untracked {
                content_matches, ..
            } => content_matches,
            Self::Tracked { .. } | Self::Unselected { .. } | Self::RivalScions { .. } => &[],
        }
    }

    /// The working definition's own snapshot identity, where this status
    /// carries one. A resolved status carries the Scion's; a divergent one
    /// carries none, because there is no single revision it stands against.
    #[must_use]
    pub fn definition_text(&self) -> Option<ContentDigest> {
        match self {
            Self::Tracked { scion, .. } => Some(scion.document_snapshot()),
            Self::Untracked {
                definition_text, ..
            }
            | Self::Unselected {
                definition_text, ..
            } => Some(*definition_text),
            Self::RivalScions { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_probe::{Probe, identity};

    #[test]
    fn identical_bytes_are_clean() {
        let mut probe = Probe::new();
        let scion = probe.revision(Probe::BASE);
        let divergence = Divergence::between(&scion, &identity(Probe::BASE));
        assert_eq!(divergence, Divergence::Clean);
        assert!(divergence.is_clean());
        assert_eq!(divergence.diverged_domains(), []);
    }

    #[test]
    fn a_comment_only_edit_is_textual_divergence_alone() {
        let mut probe = Probe::new();
        let scion = probe.revision(Probe::BASE);
        let divergence = Divergence::between(&scion, &identity(&Probe::commented()));
        assert_eq!(divergence, Divergence::TextuallyDiverged);
        assert!(!divergence.is_clean());
        assert!(
            divergence.diverged_domains().is_empty(),
            "a comment changes no domain's identity, so none is named"
        );
    }

    #[test]
    fn a_changed_workflow_names_the_ritual_domain() {
        let mut probe = Probe::new();
        let scion = probe.revision(Probe::BASE);
        let divergence = Divergence::between(&scion, &identity(&Probe::edited()));
        assert_eq!(
            divergence,
            Divergence::SemanticallyDiverged(vec![DivergedDomain::Ritual])
        );
        assert_eq!(divergence.diverged_domains(), [DivergedDomain::Ritual]);
    }

    /// Absence is an identity, not an empty record: adding or removing an
    /// optional domain changes that domain's identity.
    #[test]
    fn appearing_and_disappearing_optional_domains_are_semantic_divergence() {
        let mut probe = Probe::new();
        let plain = probe.revision(Probe::BASE);
        let overlaid = probe.revision(giwri_grammar::WORKED_EXAMPLE);

        assert_eq!(
            Divergence::between(&plain, &identity(giwri_grammar::WORKED_EXAMPLE)),
            Divergence::SemanticallyDiverged(vec![
                DivergedDomain::Ritual,
                DivergedDomain::FaultOverlay,
                DivergedDomain::RunMetadata,
            ]),
            "domains that appear are named in the fixed order"
        );
        assert_eq!(
            Divergence::between(&overlaid, &identity(Probe::BASE)),
            Divergence::SemanticallyDiverged(vec![
                DivergedDomain::Ritual,
                DivergedDomain::FaultOverlay,
                DivergedDomain::RunMetadata,
            ]),
            "domains that disappear are named too"
        );
    }

    #[test]
    fn every_domain_renders_its_stable_word() {
        for (domain, word) in [
            (DivergedDomain::Ritual, "ritual"),
            (DivergedDomain::FaultOverlay, "fault_overlay"),
            (DivergedDomain::RunMetadata, "run_metadata"),
        ] {
            assert_eq!(domain.as_str(), word);
            assert_eq!(domain.to_string(), word);
        }
    }

    #[test]
    fn a_status_carries_a_binding_a_selection_state_or_content_correspondence() {
        let mut probe = Probe::new();
        let scion = probe.revision(Probe::BASE);
        let bound = BoundRitual {
            alias: "ci".to_owned(),
            grimoire: probe.grimoire,
            bloodline: probe.bloodline,
        };
        let tracked = RitualStatus::Tracked {
            bound: bound.clone(),
            scion: Box::new(scion.clone()),
            divergence: Divergence::Clean,
            working_schema: "0.5.1",
        };
        let unselected = RitualStatus::Unselected {
            bound: bound.clone(),
            definition_text: scion.document_snapshot(),
        };
        let rivals = RitualStatus::RivalScions {
            bound,
            claimants: vec![scion.id()],
        };
        let untracked = RitualStatus::Untracked {
            content_matches: vec![scion.id()],
            definition_text: scion.document_snapshot(),
        };

        for state in [&tracked, &unselected, &rivals, &untracked] {
            assert_eq!(state.clone(), *state);
        }
        assert_ne!(tracked, unselected);
        assert_ne!(unselected, rivals);
        assert_ne!(rivals, untracked);
        assert!(format!("{tracked:?}").contains("Tracked"));
        assert!(format!("{unselected:?}").contains("Unselected"));
        assert!(format!("{rivals:?}").contains("RivalScions"));
        assert!(format!("{untracked:?}").contains("Untracked"));
        assert_eq!(
            scion.document_snapshot().domain(),
            giwri_domain::DigestDomain::DefinitionText
        );
    }
}
