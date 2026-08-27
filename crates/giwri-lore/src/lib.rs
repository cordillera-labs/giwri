//! The Ritual-facing view of workflow-definition history.
//!
//! > **Nothing is dead. It is merely cached incorrectly.**
//!
//! That is the maxim this crate is built to make true of workflow definitions.
//! A Ritual's text is a working projection of authoritative history, not the
//! state itself: what happened to a definition is a sequence of immutable
//! authoring observations, each an independently created durable historical fact
//! with its own opaque observation identity, each naming the exact bytes its
//! author had.
//!
//! # A facade, not a store
//!
//! This crate keeps nothing of its own. Every durable fact it records is a
//! [`giwri_history`] authority record — Grimoire, `RitualRevision`,
//! `TetherResolution`, Bloodline, `BloodlineAdvance`, `GrimoireDerivation` — whose
//! canonical body lives in the one logical CAS and whose identity the one
//! `RecordRegistry` admits. What this crate adds above that is the Ritual
//! vocabulary an author actually uses: track a workflow, see how the working
//! file stands, record what changed, preserve something whose place is unknown,
//! take in something from elsewhere, and check that all of it still hangs
//! together.
//!
//! # Two-level divergence
//!
//! Divergence between a working file and the revision its Bloodline selects is
//! two-level by construction: a formatting or comment edit is textual
//! divergence and nothing more, while a change to any normalized domain is an
//! unrecorded workflow change, reported rather than silently absorbed into
//! invented ancestry. Where placement is genuinely unknown — a raw edit not yet
//! reconciled, a definition pasted in from elsewhere — the model prefers an
//! honest **unresolved** or **apocryphal** revision over a confident guess.
//! Apocryphal describes provenance, never code quality.
//!
//! # What content equality does and does not establish
//!
//! Exact content identity can report correspondence among revision
//! observations, but it never establishes which observation supplied another's
//! bytes and therefore never establishes provenance or ancestry. Copied
//! observations reconverge by their observation identity; provenance requires
//! authoritative evidence beyond content equality. The one-way
//! [`legacy_import`] relies on exactly that law: it derives every identity it
//! creates from the retired layout it read, so two replicas importing the same
//! history converge instead of minting two histories for one past.

mod divergence;
mod legacy_import;
mod lore_error;
mod lore_store;

#[cfg(test)]
mod history_probe;

pub use divergence::{BoundRitual, DivergedDomain, Divergence, RitualStatus};
pub use legacy_import::{LegacyImport, import_legacy_layout, legacy_layout_present};
pub use lore_error::{LoreError, LoreErrorKind, LoreResult};
pub use lore_store::{
    AdvanceOutcome, Continuation, DEFAULT_BLOODLINE_NAME, ENGINE_STATE_DIRECTORY,
    IdenticalContentPolicy, ImportOutcome, ImportPlan, LoreStore, RecordIntent, RecordOutcome,
    RitualRegistration, RivalPolicy, StoreAudit,
};

/// The maxim this crate exists to make true of workflow definitions.
pub const OPENING_MAXIM: &str = "Nothing is dead. It is merely cached incorrectly.";
