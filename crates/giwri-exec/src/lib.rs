//! Execution, artifact-store, and local scheduling boundary for GIWRI.
//!
//! This crate's first responsibility is the one
//! `docs/storage-and-execution-view-semantics.md` §4 places between storage and
//! a running process:
//!
//! ```text
//! logical content
//!       |
//! physical object store          (giwri-store)
//!       |
//! disposable materialization cache
//!       |
//! execution-view assembly
//!       |
//! ordinary files and directories
//!       |
//! Waking process
//! ```
//!
//! Four modules divide that responsibility:
//!
//! - [`materialization_cache`] expands immutable values into ordinary files
//!   once, beneath the engine-private root, and copies them into views. It is
//!   acceleration state and holds no evidence; deleting it changes nothing
//!   observable.
//! - [`execution_view`] is the assembled tree itself, the scopes that govern
//!   it, and [`ExecutionView::aliases`] — the checkable form of §4's ban on any
//!   alias from a process-visible path into engine-authoritative storage.
//! - [`view_assembly`] composes declared scopes through the definition layer's
//!   settled path algebra, materializes what they inherit, and applies the
//!   authority each grants. It hands back a complete view or a typed rejection,
//!   never a half-built tree.
//! - [`harvest`] observes what a Waking changed in the persistence-eligible
//!   scopes. Observation only: nothing here preserves, records, or reaches a
//!   registry.
//!
//! # What this layer deliberately is not
//!
//! It is not a sandbox. Read-only permission bits are the portable floor §5
//! asks for, not an enforcement boundary; kernel-level isolation — namespaces,
//! Landlock, seccomp — is a separate concern and a separate crate. Nor does
//! anything here classify a terminal outcome, evaluate a retention policy, or
//! admit a record: §13 splits harvesting into eligibility and retention, and
//! only eligibility lives here.

mod execution_view;
mod harvest;
mod materialization_cache;
mod view_assembly;

pub use execution_view::{
    Alias, AliasReason, ExecutionView, HarvestRoot, ObservedEntry, ResolvedScope,
};
pub use harvest::{
    CandidateChange, HarvestCandidate, HarvestError, harvest_candidates, harvestable_roots,
};
pub use materialization_cache::{CacheError, CacheErrorKind, CopyMechanism, MaterializationCache};
pub use view_assembly::{
    AssemblyError, AssemblyErrorKind, BoundScope, FailureClass, MaterializationSource, ViewSpec,
    assemble,
};
