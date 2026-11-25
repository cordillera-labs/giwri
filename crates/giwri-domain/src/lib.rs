//! GIWRI's recorded domain nouns, the invariants that hold them true, and the
//! canonical bytes they are identified by: identities, digests, content refs,
//! logical paths, principals, authority, observations, time, tree, record, the
//! project-root names the engine reserves for itself, and the workspace's single
//! JCS encoder.

#[cfg(test)]
extern crate self as giwri_domain;

#[cfg(test)]
mod admission_conformance;
#[macro_use]
mod serde_string;

mod authority;
mod authority_envelope;
mod canonical_json;
mod cohort_outcome;
mod content_ref;
mod count_threshold;
mod digest;
mod digest_lookup;
mod error;
mod identity;
mod observation;
mod path;
mod prelaunch_reason;
mod principal;
mod record;
mod reserved;
mod sandbox_classification;
mod secret_unavailability;
mod terminal_classification;
mod time;
mod tree;

pub use authority::{
    AuthorityClass, AuthorityTarget, EnginePrivateRoot, ReservedNamespace, WorkflowBinding,
};
pub use authority_envelope::{
    ASSURANCES, AuthorityEnvelopeError, CLOCK_QUALITIES, EnvelopeReader, INTERFACES,
    PRINCIPAL_KINDS, SELECTION_SOURCES, assurance_keyword, authority_envelope,
    clock_quality_keyword, interface_keyword, principal_kind_keyword, principal_ref_value,
    read_authority_envelope, read_principal_reference, selection_source_keyword,
};
pub use canonical_json::{CANONICAL_RECORD_SCHEMA, CanonicalJson, CanonicalJsonError};
pub use cohort_outcome::{
    CohortForm, CohortSelection, select_cohort_outcome, select_cohort_outcome_members,
};
pub use content_ref::ContentRef;
pub use count_threshold::CountThreshold;
pub use digest::{ContentDigest, DigestAlgorithm, DigestDomain, DigestError, render_bare_hex};
pub use error::{BindingError, ErrorCode};
pub use identity::{
    ExpansionSiteId, GraphDefinitionId, IdError, PrincipalId, ProjectId, ProjectIdError,
    StorageObjectId,
};
pub use observation::{
    ActivationId, AttentionId, CaptureObservationId, ExecutionContinuationId, ExecutorInstanceId,
    ExpansionInstanceId, GateId, GraphInstanceId, IntermentEventId, MappedOccurrenceId,
    ObservationIdError, PromotionEventId, PublishAttemptId, ResurrectionEventId, WakingId,
};
pub use path::{LogicalPath, LogicalPathError};
pub use prelaunch_reason::PreLaunchReason;
pub use principal::{
    Assurance, AuthorityContext, Interface, InvocationCause, OperationMessage,
    OperationMessageError, PrincipalCandidate, PrincipalCandidates, PrincipalKind, PrincipalRef,
    PrincipalUse, SelectionSource,
};
pub use record::{RecordId, RecordIdError, RecordKind};
pub use reserved::{ENGINE_RESERVED_CAPTURE_SEGMENTS, ENGINE_STATE_DIRECTORY, GIT_DIRECTORY};
pub use sandbox_classification::{SetupStage, SetupStep, UnavailableReason};
pub use secret_unavailability::SecretUnavailable;
pub use terminal_classification::{AttemptKind, DetailCode, Disposition, EvidenceShape};
pub use time::{ClockQuality, ObservationDuration, ObservationTimestamp};
pub use tree::{TreeEntry, TreeEntryKind, TreeError, TreeRecord};
