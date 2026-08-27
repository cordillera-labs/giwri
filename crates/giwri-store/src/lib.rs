//! The durable substrate everything else in GIWRI eventually rests on.
//!
//! > **Successful Preserve means the immutable content is durable.**
//!
//! There is one logical universe of immutable content — the content-addressed
//! store — and one narrow seam beneath it through which physical backends are
//! reachable:
//!
//! ```text
//!            domain semantics
//!                   |
//!                   v
//!            RecordRegistry            (not this crate, not yet)
//!      transactional identity authority
//!                   |
//!                   v
//!             ContentStore
//!         all immutable content
//!                   |
//!                   v
//!          PhysicalObjectStore
//!    filesystem / memory / database / remote
//! ```
//!
//! The crate deliberately knows nothing about workflows, definitions, history,
//! or execution. It knows bytes, the identities that name them, and what it
//! takes to make them survive a power cut. Everything above it is a different
//! crate's problem, which is what keeps the backend replaceable.
//!
//! Three commitments hold the design together:
//!
//! - **Preserve is durable on acknowledgement.** [`ContentStore::preserve`]
//!   returns only after the backend's durability barrier completed, and returns
//!   a [`Preserved`] token that nothing outside the store can forge. When the
//!   record registry arrives it will accept only that token for newly
//!   referenced values, so *Preserve before Record* becomes a rule the type
//!   system enforces rather than a rule somebody has to remember.
//! - **Identity is never physical.** A [`giwri_core::ContentDigest`] means the
//!   same thing whichever adapter holds the bytes, and the same digest round
//!   trips through [`LocalObjectStore`] and [`MemoryObjectStore`] alike. What
//!   comes back out is verified against the identity that named it before any
//!   caller sees it.
//! - **Backends state what they can promise.** Each adapter declares
//!   [`ObjectStoreCapabilities`], and [`run_object_store_conformance`] runs
//!   exactly the cases it claimed, skips the rest by name, and reports the
//!   properties no case exercises yet.
//!
//! Interruption is a first-class subject rather than an afterthought. Every
//! durability boundary an insertion crosses is a named [`FailPoint`], and a
//! [`DurabilityObserver`] may stop the operation at any of them — in ordinary
//! builds, not only in test builds. What that leaves behind is always one of
//! exactly two states: the value is absent, or the value is present and
//! verifies. Unreferenced residue from an interrupted insertion is valid and
//! reclaimable. A half-written object under a real identity is not reachable at
//! all.

mod conformance;
mod content;
mod durability;
mod local_objects;
mod memory_objects;
mod object_store;
mod store_error;
mod tree_store;

pub use conformance::{
    CaseOutcome, ConformanceCase, ConformanceReport, run_object_store_conformance,
};
pub use content::{ContentStore, Preserved, physical_identity};
pub use durability::{
    Continue, DurabilityObservation, DurabilityObserver, FailPoint, RecordingDurability,
    UnobservedDurability, synchronize_directory, synchronize_file,
};
pub use local_objects::LocalObjectStore;
pub use memory_objects::MemoryObjectStore;
pub use object_store::{
    ObjectStat, ObjectStoreCapabilities, ObjectStoreProperty, PhysicalObjectStore, PutOutcome,
};
pub use store_error::{StoreError, StoreErrorKind, StoreResult};
