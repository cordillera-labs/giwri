//! The authoritative store of workflow-definition history.
//!
//! > **Nothing is dead. It is merely cached incorrectly.**
//!
//! That is the maxim this crate is built to make true of workflow definitions.
//! A Ritual's text is a working projection of authoritative definition state,
//! not the state itself: what happened to a definition is a sequence of
//! immutable authoring events, each one an independently created durable
//! historical fact with its own opaque observation identity, each naming the
//! exact bytes its author had.
//!
//! The store keeps three things and no more:
//!
//! - **revisions** — immutable records of authoring events, keyed by
//!   [`giwri_core::DefinitionRevisionId`]. Never content-addressed: two authors
//!   independently recording byte-identical text remain two distinct facts,
//!   and copied records reconverge idempotently by identity;
//! - **registrations** — one head pointer per tracked Ritual, the only mutable
//!   thing here, moved only by compare-and-set against the revision the caller
//!   expected to find, so concurrent authors produce siblings rather than
//!   last-writer-wins;
//! - **snapshots** — the exact authored bytes, content-addressed under their
//!   `definition-text` digest, because *execution may proceed with unbound
//!   lineage; it should not proceed without preserving the definition*.
//!
//! Divergence between a working file and its registered revision is two-level
//! by construction: a formatting or comment edit is textual divergence and
//! nothing more, while a change to any normalized domain is an unregistered
//! workflow change, reported rather than silently absorbed into invented
//! lineage. Where lineage is genuinely unknown — a raw edit not yet
//! reconciled, a definition pasted in from elsewhere — the store prefers an
//! honest **unbound** or **apocryphal** revision over a confident guess.
//! Apocryphal describes provenance, never code quality.
//!
//! Reconciling independently created histories is deliberately out of scope.
//! Exact content identity can report correspondence among revision
//! observations, but it never establishes which observation supplied another
//! observation's bytes and therefore never establishes provenance or lineage.
//! Copied revision records reconverge by their revision observation identity;
//! provenance requires authoritative evidence beyond content equality.

mod divergence;
mod lore_error;
mod lore_store;
mod record_json;
mod revision_records;
mod store_files;

pub use divergence::{DivergedDomain, Divergence, RitualStatus};
pub use lore_error::{LoreError, LoreErrorKind, LoreResult};
pub use lore_store::{
    IdenticalContentPolicy, ImportOutcome, ImportPlan, LoreStore, RitualRegistration, StoreAudit,
};
pub use revision_records::{
    BindingStatus, DefinitionRevisionRecord, ProvenanceNote, ProvenanceNoteError,
    REVISION_RECORD_SCHEMA, RITUAL_RECORD_SCHEMA, RegisteredRitual, RevisionOrigin,
};
pub use store_files::ENGINE_STATE_DIRECTORY;

/// The maxim this crate exists to make true of workflow definitions.
pub const OPENING_MAXIM: &str = "Nothing is dead. It is merely cached incorrectly.";
