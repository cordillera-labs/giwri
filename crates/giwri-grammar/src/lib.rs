//! GIWRI's authored surface as text: parsed one key at a time, and the
//! vocabulary those files may name.
//!
//! Two files are authored: `giwri.toml` project configuration, and Ritual root
//! documents carrying the three independently normalized semantic domains. This
//! crate turns their text into typed values and rejects everything the surface
//! does not define — unknown keys, unknown vocabulary, non-canonical names, and
//! non-portable paths — locating each rejection at the authored key that failed.
//!
//! The surface is not the semantics. Parsing is strictly local: one authored
//! key at a time, one construct at a time. Cross-construct meaning is a second
//! stage and a second crate's: `giwri-ritual` validates a parsed Ritual into
//! its graph and its plan.
//!
//! What this crate does settle beyond a single key is the relations that hold
//! between the authored tables before any Ritual is elaborated — whether one
//! Capture selection refines another's grant ([`validate_refinement`]), and
//! whether a well-formed, algebraically valid construct has no effect at all:
//! [`Capture::useless_narrowing`] reports that as a located [`CaptureWarning`]
//! the caller surfaces without failing.
//!
//! [`vocabulary`] is where every name an author may write is defined, once.

#[cfg(test)]
extern crate self as giwri_grammar;

#[cfg(test)]
mod admission_conformance;
mod admission_predicate;
mod admission_value;
mod argument;
mod attempt_test;
mod authored_duration;
mod byte_limit;
mod cache_name;
mod capture_disposition;
mod capture_refinement;
mod cohort_outcome;
mod composition;
mod consumer_control;
mod consumer_group;
mod detail_test;
mod document;
mod error;
mod fault_overlay;
mod gate_outcome;
mod input_declaration;
mod input_validation;
mod json_shape;
mod name;
mod output_path;
mod path_overlap;
mod project;
mod reader;
mod recurrence_annotation;
mod report_acknowledgement;
mod retry_policy;
mod ritual;
mod runtime_source;
mod scope;
mod secret_requirement;
mod value_comparison;
mod value_contract;
mod value_source;
pub mod vocabulary;
mod worked_example;

pub use admission_predicate::{AdmissionAtom, AdmissionPredicate};
pub use admission_value::{
    AdmissionValuePath, AdmissionValuePathError, AdmissionValueSource, IterationField,
};
pub use argument::ArgumentDefinition;
pub use attempt_test::{AttemptTest, PreLaunchMatch};
pub use authored_duration::{AuthoredDuration, AuthoredDurationError, DurationUnit};
pub use byte_limit::{ByteLimit, ByteLimitError, ByteUnit};
pub use cache_name::{CacheName, CacheNameError};
pub use capture_disposition::{ExcludeIndex, NodeDisposition, disposition};
pub use capture_refinement::{RefinementError, validate_refinement};
pub use cohort_outcome::{CohortOutcome, CohortThreshold, Criterion, CriterionAtom};
pub use composition::{
    Alcove, AlcoveContract, CompositionDeclarations, ImportedContract, StandaloneSource,
};
pub use consumer_control::ConsumerControl;
pub use consumer_group::{ConsumerGroup, FailFast};
pub use detail_test::{DetailEvidence, DetailTest};
pub use document::{
    ConsumerRitualDocument, DomainSchemas, SCHEMA_VERSION, SchemaVersion, SchemaVersionError,
};
pub use error::{DefinitionError, DefinitionErrorKind};
pub use fault_overlay::{FaultOverlay, FaultRule};
pub use gate_outcome::{GateOutcome, GateSelector};
pub use input_declaration::{
    ConsumerInput, ConsumerInputSource, ConsumerStdin, InputDelivery, InputValueSource, TypedInput,
    TypedStdin,
};
pub use input_validation::{TypedInputDeliveryError, validate_consumer_input_deliveries};
pub use json_shape::{JsonShape, JsonShapeViolation, JsonShapeViolationKind, MAX_JSON_SHAPE_DEPTH};
pub use name::{
    Name, NameError, RESERVED_PRODUCER_NAME, RESERVED_PROJECT_SLOT, SlotRef, SlotRefError,
};
pub use output_path::OutputPath;
pub use path_overlap::{Containment, capture_containment, containment, equal_scope_join, refines};
pub use project::{
    Capture, CaptureWarning, CaptureWarningKind, Project, ProjectConfig, RitualBinding,
    UnmappedPolicy,
};
pub use recurrence_annotation::{MaxVisitsDeclaration, StateDeclaration};
pub use report_acknowledgement::{Acknowledged, Acknowledgements, ReportKind, ReportQualifier};
pub use retry_policy::RetryPolicy;
pub use ritual::{
    AccessMode, Adapter, AmbiguousRetry, Binding, BindingKind, BoundarySummon, Capability,
    CapabilityClass, CaptureSummon, ConsumerExpansion, ConsumerGather, ConsumerRitual,
    ConsumerSummon, DiagnosticCapture, Disposition, GatherSlot, NameService, PayloadIdentity,
    PublishDestination, PublishSummon, ReusePolicy, RuntimeDefinition, SlotKind, StreamName,
    StreamSlot, SummonSlot,
};
pub use runtime_source::{
    MAXIMUM_PACKAGE_PATH, MAXIMUM_PACKAGES, NixAttributePath, NixInstallable, NixInstallableError,
    NixPackageSet, NixPackageSetError, NixRuntimeSource, NixpkgsRevision, OciDigest,
    OciImmutability, OciReference, OciReferenceError, OciRuntimeSource, OciTag, RuntimeSource,
};
pub use scope::{
    CapturePattern, CapturePatternError, ENGINE_RESERVED_CAPTURE_SEGMENTS, ViewPath, ViewPathError,
};
pub use secret_requirement::{
    EnvironmentVariableName, EnvironmentVariableNameError, SecretDelivery, SecretFileName,
    SecretFileNameError, SecretRequirement, secret_path_variable,
};
pub use value_comparison::ValueComparison;
pub use value_contract::{
    ContractSide, ValueContract, ValueContractCompatibilityError,
    validate_value_contract_compatibility,
};
pub use value_source::{ValuePath, ValueSource, ValueSourceError, VisitValue};
pub use vocabulary::reserved::ReservedPaths;
pub use worked_example::WORKED_EXAMPLE;
