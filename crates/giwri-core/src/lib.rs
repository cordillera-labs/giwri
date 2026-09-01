//! Core identities and invariant types for GIWRI.

mod authority;
mod content_ref;
mod digest;
mod digest_lookup;
mod error;
mod identity;
mod observation;
mod path;
mod principal;
mod record;
mod time;
mod tree;

pub use authority::{
    AuthorityClass, AuthorityTarget, EnginePrivateRoot, ReservedNamespace, WorkflowBinding,
};
pub use content_ref::{ContentRef, render_bare_hex};
pub use digest::{ContentDigest, DigestAlgorithm, DigestDomain, DigestError};
pub use error::{BindingError, ErrorCode};
pub use identity::{ExpansionSiteId, GraphDefinitionId, IdError, PrincipalId, StorageObjectId};
pub use observation::{
    ActivationId, AttentionId, CaptureObservationId, ExecutionContinuationId, ExecutorInstanceId,
    ExpansionInstanceId, GateId, GraphInstanceId, IntermentEventId, MappedOccurrenceId,
    ObservationIdError, PromotionEventId, PublishAttemptId, ResurrectionEventId, WakingId,
};
pub use path::{LogicalPath, LogicalPathError};
pub use principal::{
    Assurance, AuthorityContext, Interface, InvocationCause, OperationMessage,
    OperationMessageError, PrincipalCandidate, PrincipalCandidates, PrincipalKind, PrincipalRef,
    PrincipalUse, SelectionSource,
};
pub use record::{RecordId, RecordIdError, RecordKind};
pub use time::{ClockQuality, ObservationDuration, ObservationTimestamp};
pub use tree::{TreeEntry, TreeEntryKind, TreeError, TreeRecord};
