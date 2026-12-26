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
//!            RecordRegistry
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
//!   a [`Preserved`] token that nothing outside the store can forge. An adapter
//!   that does not claim [`ObjectStoreProperty::DurableAfterAck`] cannot
//!   complete a Preserve at all — [`MemoryObjectStore`] honestly declines the
//!   claim and so never mints the token; fixtures that want its speed without
//!   its honesty say so by wrapping it in [`AssumedDurable`].
//!   [`RecordTransaction::admit`] accepts only that token, so *Preserve before
//!   Record* is a rule the type system enforces rather than a rule somebody has
//!   to remember, and [`DurableRecordRegistry`] re-checks presence before its
//!   barrier so the one invalid recovered state — authority whose content the
//!   store cannot provide — has no moment at which it could be created.
//! - **Identity is never physical.** A [`giwri_domain::ContentDigest`] means the
//!   same thing whichever adapter holds the bytes, and the same digest round
//!   trips through [`LocalObjectStore`] and [`MemoryObjectStore`] alike. What
//!   comes back out is verified against the identity that named it before any
//!   caller sees it.
//! - **Backends state what they can promise.** Each adapter declares
//!   [`ObjectStoreCapabilities`] or [`RegistryCapabilities`], and
//!   [`run_object_store_conformance`] and [`run_record_registry_conformance`]
//!   run exactly the cases it claimed, skip the rest by name, and report the
//!   properties no case exercises yet.
//!
//! Above the content store sits the layer that decides which of those immutable
//! values carry historical authority. [`RecordRegistry`] admits
//! `RecordId -> ContentDigest` associations in transactions that become durable
//! and visible together or not at all, over a backend nothing above it can see:
//! [`DurableRecordRegistry`] over an embedded transactional file, and
//! [`MemoryRecordRegistry`] beside it, held to one suite of cases. Admitting one
//! identity to the same body twice converges; admitting it to a different body
//! is an integrity failure that changes nothing.
//!
//! Interruption is a first-class subject rather than an afterthought. Every
//! durability boundary an insertion crosses is a named [`FailPoint`], and a
//! [`DurabilityObserver`] may stop the operation at any of them — in ordinary
//! builds, not only in test builds. What that leaves behind is always one of
//! exactly two states: the value is absent, or the value is present and
//! verifies. Unreferenced residue from an interrupted insertion is valid and
//! reclaimable. A half-written object under a real identity is not reachable at
//! all.
//!
//! What an interruption left is then a question with one answer rather than an
//! opinion. [`verify`] walks a reopened store exhaustively through the same
//! trusted primitives ordinary reads use — no second digest implementation, no
//! second decoder, no parallel validator — and [`RecoveryState`] classifies what
//! it found against what the interrupted operation had promised: valid
//! unreachable residue, valid truthful partial completion, or an integrity
//! failure that fails closed. [`run_crash_conformance`] drives every named
//! boundary of both layers, and the cross-layer sequences the durability
//! contract lists, through exactly that reopen-and-classify answer.

mod assumed_durable;
mod conformance;
mod content;
mod content_index;
mod content_resolution;
mod crash_conformance;
mod durability;
mod durable_content_index;
mod durable_registry;
mod local_objects;
mod memory_objects;
mod memory_registry;
mod object_store;
mod preserve_observation;
mod record_registry;
mod recovery;
mod registry_conformance;
mod registry_snapshot;
mod store_error;
mod store_stats;
mod tree_comparison;
mod tree_store;

pub use assumed_durable::AssumedDurable;
pub use conformance::{
    CaseOutcome, ConformanceCase, ConformanceReport, run_object_store_conformance,
};
pub use content::{ContentStore, Preserved, digest_from_physical_identity, physical_identity};
pub use content_index::{
    CONTENT_DESCRIPTOR_VERSION, ContentDescriptor, ContentIndex, ContentKind,
    ContentRepresentation, MemoryContentIndex, render_hex as render_content_id,
};
pub use content_resolution::{
    ContentIndexRecovery, rebuild_local_content_index, recover_local_content_index,
    resolve_content_ref, verify_local_content_index,
};
pub use crash_conformance::{
    CrashCase, CrashConformanceReport, CrashOutcome, CrashProject, InterruptedAt, OpenProject,
    run_crash_conformance,
};
pub use durability::{
    Continue, DurabilityObservation, DurabilityObserver, DurabilityPoint, FailPoint,
    RecordingDurability, RegistryFailPoint, UnobservedDurability, synchronize_directory,
    synchronize_file,
};
pub use durable_content_index::{CONTENT_INDEX_LOCATION, DurableContentIndex};
pub use durable_registry::{DurableRecordRegistry, DurableTransaction, REGISTRY_HELD_ELSEWHERE};
pub use local_objects::LocalObjectStore;
pub use memory_objects::MemoryObjectStore;
pub use memory_registry::{MemoryRecordRegistry, MemoryTransaction};
pub use object_store::{
    ObjectStat, ObjectStoreCapabilities, ObjectStoreProperty, PhysicalObjectStore, PutOutcome,
};
pub use preserve_observation::{PreserveObservation, PreserveObserver, RecordingPreserveObserver};
pub use record_registry::{
    Finalized, PreservedContent, RecordRegistry, RecordTransaction, RegisteredRecord,
    RegistryCapabilities, RegistryProperty,
};
pub use recovery::{
    EnumeratesContent, IntegrityFailureKind, Promised, RecoveryState, VerificationReport, verify,
};
pub use registry_conformance::{
    RegistryCaseOutcome, RegistryConformanceCase, RegistryConformanceReport,
    run_record_registry_conformance,
};
pub use registry_snapshot::{RegistrySnapshot, SnapshotTransaction};
pub use store_error::{StoreError, StoreErrorKind, StoreResult};
pub use store_stats::ContentInventoryStats;
pub use tree_comparison::{ComparedEntry, TreeChange};
