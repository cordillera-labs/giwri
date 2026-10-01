//! The frozen GIWRI history authority family, above the CAS and the record
//! registry.
//!
//! Six record families carry every durable historical decision GIWRI makes about
//! workflow definitions:
//!
//! ```text
//! Grimoire             one portable historical entity
//! RitualRevision       one immutable authoring observation inside it
//! TetherResolution     additive ancestry authority for an unresolved revision
//! Bloodline            one named maintained continuation
//! BloodlineAdvance     one selection event against one observed frontier
//! GrimoireDerivation   fork provenance across a Grimoire boundary
//! ```
//!
//! Two laws shape all of it.
//!
//! > **Persist authority decisions, not every derived classification those
//! > decisions make possible.**
//!
//! Scion, tetheredness, effective ancestry, and a Bloodline's historical
//! corridor are therefore queries in [`history_query`], never records. No
//! `ScionRecord`, no `CurrentBloodlineHead`, no per-revision Bloodline
//! membership, no `tethered` flag.
//!
//! > **Divergence is preserved state, not a conflict to be resolved by
//! > recency.**
//!
//! Rival Scion claimants and same-name Bloodlines after convergence are both
//! valid histories. They are surfaced for explicit reconciliation and never
//! settled by arrival order, wall-clock time, or UUID ordering — which is why
//! the local authoring rules that *would* refuse them are a separate band of
//! check from the absorption rules that must accept them.
//!
//! # Storage boundary
//!
//! This crate contains no storage code. A record body is an ordinary canonical
//! CAS value; the registry admits `RecordId -> ContentDigest` and is not a
//! second byte store. Preservation, admission, reading, and verification all
//! compose `giwri-store` primitives through [`history_validation`], which is the
//! one trusted path any record must pass to be believed.

mod advance;
mod bloodline;
mod derivation;
mod grimoire;
mod history_error;
#[cfg(test)]
mod history_fixture;
mod history_query;
mod history_validation;
mod record_body;
mod ritual_revision;
mod tether;

pub use advance::{BloodlineAdvance, ObservedFrontier};
pub use bloodline::Bloodline;
pub use derivation::GrimoireDerivation;
pub use grimoire::Grimoire;
pub use history_error::{HistoryError, HistoryErrorKind, HistoryResult};
pub use history_query::{
    Selection, advance_frontier, bloodline_by_name, descends_from, effective_parents,
    grimoire_root, scion, scion_claimants, tethered,
};
pub use history_validation::{
    HistoryClosure, HistoryOperationError, HistoryRecord, HistoryVerificationReport,
    OperationResult, establish_grimoire, load_history, preserve_record, record_observation,
    verify_history,
};
pub use record_body::{
    AuthorshipEvidence, BloodlineAdvanceId, BloodlineId, GrimoireDerivationId, GrimoireId,
    HistoryIdentity, HistoryName, RitualRevisionId, SourceEvidence, TetherResolutionId,
};
pub use ritual_revision::{Ancestry, NormalizedDomains, ParentSet, RitualRevision};
pub use tether::TetherResolution;
