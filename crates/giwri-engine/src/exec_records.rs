//! The three execution record families, and the two moments they become
//! authoritative.
//!
//! `docs/crash-and-power-loss-durability-contract.md` §5 and §6 give this
//! module exactly two shapes, and they are not the same shape:
//!
//! ```text
//! construct Waking record          process terminates
//! Preserve Waking record body              |
//! RecordRegistry finalize Waking   harvest eligible immutable values
//!         |                                |
//!         v                        Preserve outputs/evidence durably
//! user code may be spawned                 |
//!                                  Preserve canonical terminal record bodies
//!                                          |
//!                                          v
//!                                  WakingResult + (ActivationResolution
//!                                                 | terminal disposition)
//!                                  finalize atomically
//! ```
//!
//! [`record_waking`] is the first. It admits one identity, alone, and returning
//! from it is the *only* thing that authorizes user code — which is why it
//! takes no sandbox, no view, and no command: nothing it can be handed could
//! let it start a process, so the ordering cannot be violated by rearranging
//! this module.
//!
//! [`record_terminal`] is the second. It admits the `WakingResult` and, when
//! that attempt determines the Activation's fate, the corresponding
//! `ActivationResolution` or terminal disposition, in one transaction. When the
//! attempt does not determine it — a retryable failure — the `WakingResult`
//! records **alone**, and the Activation is left unresolved on purpose:
//!
//! > A retryable failure records its `WakingResult` while leaving the
//! > Activation unresolved.
//!
//! # Preserve before Record, structurally
//!
//! Every body is preserved before any identity is admitted, and every value a
//! body references is preserved before the body is. That is not a convention
//! here: [`giwri_store::RecordTransaction::admit`] accepts a `Preserved` token
//! and nothing else, so the one invalid recovered state — authority naming
//! content the store cannot provide — has no moment at which it could be
//! created.
//!
//! # What the terminal records may and may not say
//!
//! A `WakingResult` is the terminal fact of one *attempt*. An
//! `ActivationResolution` is the semantic fate of the *Activation*. Collapsing
//! them would make "resolved" a property of a process rather than of a
//! workflow, and [`TerminalGroupError`] refuses every pairing in which they
//! would disagree — a resolution beside a failed attempt, a disposition of
//! `resolved`, a fate naming a different Activation, a resolution based on a
//! different Waking.

#![cfg_attr(test, allow(unused_imports))]

mod activation_resolution;
mod admission;
mod cleanup;
mod envelope;
mod harvest_evidence;
mod stdio;
mod unpublished_cache;
mod waking;
mod waking_result;

pub use activation_resolution::{
    ActivationFate, ActivationResolution, ActivationResolutionFacts, Basis,
    OutcomeSelectionEvidence, recorded_slot_values,
};
pub(crate) use admission::publish_staged_result;
pub use admission::{
    ExecutionRecordError, TerminalGroupError, WakingAdmissions, publish_staged_terminal,
    record_terminal, record_waking, stage_terminal,
};
pub(crate) use admission::{first_absent, misadmitted};
pub use cleanup::CleanupOutcome;
pub use envelope::{EnvelopeCache, EnvelopeScope, EnvelopeSummary, StreamEnvelope};
#[cfg(test)]
use harvest_evidence::preserve_leaf;
pub use harvest_evidence::{
    EvidenceRetention, HarvestEvidenceError, HarvestedChange, HarvestedValue, harvest_evidence,
};
pub use stdio::{CaptureRetention, StdioFacts, StreamFact};
pub use unpublished_cache::{UnpublishedCache, UnpublishedReason};
pub use waking::{ObtainedRuntimeReference, WAKING_RECORD_SCHEMA, Waking};
pub use waking_result::{
    RecordedSlot, WakingResult, WakingResultConditionFacts, WakingResultEvidence, WakingResultFacts,
};
#[cfg(test)]
use waking_result::{elapsed_millis, milliseconds};

#[cfg(test)]
use crate::activation::{ActivationPlan, AttemptCoordinates, ReuseOutcome};
#[cfg(test)]
use crate::execution_view::{ExecutionView, leaf_content};
#[cfg(test)]
use crate::harvest::{CandidateChange, HarvestError, harvest_candidates};
#[cfg(test)]
use crate::process_environment::{EffectiveEnvironment, EnvironmentVariableSource};
#[cfg(test)]
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, body_with_schema, decode_timestamp, member, parsed,
    record_identity, timestamp_value,
};
#[cfg(test)]
use crate::resource_ceilings::EffectiveResourceCeilings;
#[cfg(test)]
use crate::reuse_decision::ReuseDecision;
#[cfg(test)]
use crate::reuse_key::ReuseKey;
#[cfg(test)]
use crate::secret_resolution::SecretDeliveryProvenance;
#[cfg(test)]
use crate::slot_observation::{SlotCandidate, SlotFailure, SlotObservation};
#[cfg(test)]
use crate::terminal::{AttemptOutcome, DetailCode, TerminalClassification};
#[cfg(test)]
use crate::terminal_disposition::TerminalDisposition;
#[cfg(test)]
use giwri_domain::CanonicalJson;
#[cfg(test)]
use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, ExecutionContinuationId, ExecutorInstanceId,
    ObservationDuration, ObservationTimestamp, RecordId, RecordKind, TreeEntryKind, WakingId,
};
#[cfg(test)]
use giwri_grammar::BindingKind;
#[cfg(test)]
use giwri_grammar::{AmbiguousRetry, Disposition, Name, ReusePolicy, ViewPath};
#[cfg(test)]
use giwri_sandbox::NetworkAuthority;
#[cfg(test)]
use giwri_sandbox::SandboxKind;
#[cfg(test)]
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
};
#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(test)]
use std::fmt;
#[cfg(test)]
use std::io;

#[cfg(test)]
#[path = "exec_records/tests.rs"]
mod tests;
