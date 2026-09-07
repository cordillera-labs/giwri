//! Typed model and strict parser for GIWRI's authored surface.
//!
//! Two files are authored: `giwri.toml` project configuration, and Ritual
//! root documents carrying the three independently normalized semantic
//! domains. This crate turns their text into typed values and rejects
//! everything the surface does not define — unknown keys, unknown vocabulary,
//! non-canonical names, and non-portable paths — locating each rejection at
//! the authored key that failed.
//!
//! The surface is not the semantics. Parsing is strictly local: one authored
//! key at a time, one construct at a time. Cross-construct meaning is a second
//! stage — [`ValidatedRitual::validate`] resolves every reference, derives the
//! edge set, enforces the declared-root and reachability rules, rejects chant
//! circles, and composes each Summon's declared path scopes.
//!
//! A construct that is well-formed and algebraically valid but has no effect is
//! neither rejected nor silently kept: [`Capture::useless_narrowing`] reports it
//! as a located [`CaptureWarning`] the caller surfaces without failing.

mod authored_duration;
mod authority_envelope;
mod byte_limit;
mod canonical_json;
mod capture_refinement;
mod document;
mod document_identity;
mod document_normalization;
mod elaborated_graph;
mod error;
mod fault_overlay;
pub mod grammar;
mod graph;
mod graph_error;
mod name;
mod path_overlap;
mod project;
mod reader;
mod record_members;
mod ritual;
mod runtime_identity;
mod runtime_source;
mod scope;
mod secret_requirement;
mod static_plan;
mod worked_example;

pub use authored_duration::{AuthoredDuration, AuthoredDurationError, DurationUnit};
pub use authority_envelope::{
    ASSURANCES, AuthorityEnvelopeError, CLOCK_QUALITIES, EnvelopeReader, INTERFACES,
    PRINCIPAL_KINDS, SELECTION_SOURCES, assurance_keyword, authority_envelope,
    clock_quality_keyword, interface_keyword, principal_kind_keyword, principal_ref_value,
    read_authority_envelope, read_principal_reference, selection_source_keyword,
};
pub use byte_limit::{ByteLimit, ByteLimitError, ByteUnit};
pub use canonical_json::{CanonicalJson, CanonicalJsonError};
pub use capture_refinement::{RefinementError, validate_refinement};
pub use document::{
    DomainSchemas, RitualDocument, SCHEMA_VERSION, SchemaVersion, SchemaVersionError,
};
pub use document_identity::{DocumentIdentity, IdentityError};
pub use document_normalization::{
    CANONICAL_RECORD_SCHEMA, NormalizationError, NormalizationErrorKind,
    normalized_fault_overlay_record, normalized_ritual_record, normalized_run_metadata_record,
};
pub use elaborated_graph::{elaborated_graph_digest, elaborated_graph_record};
pub use error::{DefinitionError, DefinitionErrorKind};
pub use fault_overlay::{FaultOverlay, FaultRule};
pub use graph::{
    DerivedEdge, EdgeBinding, EffectivePolicy, ProducerKind, RelationKind, StructuralRelation,
    ValidatedRitual, ValueSource,
};
pub use graph_error::{GraphError, GraphErrorKind};
pub use name::{
    Name, NameError, RESERVED_PRODUCER_NAME, RESERVED_PROJECT_SLOT, SlotRef, SlotRefError,
};
pub use path_overlap::{Containment, capture_containment, containment, equal_scope_join, refines};
pub use project::{
    Capture, CaptureWarning, CaptureWarningKind, Project, ProjectConfig, RitualBinding,
};
pub use ritual::{
    AccessMode, Adapter, AmbiguousRetry, Binding, BindingKind, BoundarySummon, Capability,
    CapabilityClass, CaptureSummon, DiagnosticCapture, Disposition, Expansion, Gather, GatherSlot,
    InputEntry, InputSource, ItemBinding, OutputPolicy, PublishSummon, ReusePolicy, Ritual,
    RuntimeDefinition, SlotKind, StreamName, StreamSlot, Summon, SummonSlot,
};
pub use runtime_identity::{EffectiveRuntime, effective_runtime, runtime_definition_identity};
pub use runtime_source::{
    NixInstallableError, NixRuntimeSource, OciDigest, OciImmutability, OciReference,
    OciReferenceError, OciRuntimeSource, OciTag, RuntimeSource,
};
pub use scope::{
    CapturePattern, CapturePatternError, ENGINE_RESERVED_CAPTURE_SEGMENTS, ViewPath, ViewPathError,
};
pub use secret_requirement::{
    EnvironmentVariableName, EnvironmentVariableNameError, SecretDelivery, SecretFileName,
    SecretFileNameError, SecretRequirement, secret_path_variable,
};
pub use static_plan::StaticPlan;
pub use worked_example::WORKED_EXAMPLE;
