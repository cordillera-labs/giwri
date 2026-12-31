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

//! # Before any of that: what the inputs even are
//!
//! Three further modules sit *before* view assembly rather than beneath it, and
//! implement `docs/state-transition-and-dataflow-semantics.md` §§3–6:
//!
//! - [`projection`] is the immutable value bound into one view: the kind of
//!   node it fills and the content identity that fills it.
//! - [`input_resolution`] pairs declared bindings with the exact values their
//!   predecessors' recorded facts supply, and produces one
//!   [`ResolvedInputSet`]. Validation refuses overlapping input targets, so the
//!   values of one set never describe one node. The set becomes durable
//!   through [`record_resolved_inputs`] before the Waking that names it,
//!   because §4.1 requires an Activation's semantic inputs to be
//!   reconstructable rather than rediscovered.
//! - [`terminal_disposition`] is the semantic fate of one Activation, and the
//!   one way a Waking-free fate is recorded.
//!
//! [`record_encoding`] holds the canonical body frame those three share.
//!
//! Nothing here plans reuse, authorizes a Waking, or schedules anything. This
//! layer answers only the question that must be settled first: *what immutable
//! values does this Activation execute against?*

//! # And before *that*: how anything becomes immutable at all
//!
//! One more group sits ahead of the inputs, at the boundary
//! `docs/storage-and-execution-view-semantics.md` §15 places above this whole
//! layer — where the ordinary mutable project root, which is not a
//! materialization and not authoritative execution state, crosses into GIWRI:
//!
//! - [`capture_walk`] is the canonical filesystem walk and the durable Preserve
//!   of what it observed, bounded by `giwri.toml` and nothing else.
//! - [`git_provenance`] observes what Git says about where that state came from.
//!   Annotation, always optional, never content identity.
//! - [`capture`] composes them into the one operation that preserves the
//!   content and then records one observation of it — with no `GraphInstance`,
//!   Activation, or Waking anywhere in its signature, because §11 requires a
//!   standalone Capture to be possible without inventing any.
//!
//! And one module crosses back outward:
//!
//! - [`publish`] applies a preserved tree to an external mutable filesystem in
//!   §13.1's create-only safe mode, refusing every collision before it writes
//!   anything and recording one `PublishAttempt` that states what actually
//!   happened. It is an explicit effect: nothing else in this crate reaches it,
//!   and no Preserve or Record implies it.
//! - [`publish`] also carries the bare-file shape of the same crossing:
//!   `publish_safe_file` shares the boundary, the outcome vocabulary, and the
//!   `PublishAttempt` family with tree Publish rather than forking them.
//!
//! Merge and force publication, which displace existing destination state and
//! therefore carry §15's preservation-first obligations, are not implemented.

//! # And above all of it: the layer that actually runs something
//!
//! Everything above answers a question that must be settled *before* a process
//! exists. Six more modules compose those answers into the one operation that
//! lets one exist, implementing the ordering
//! `docs/control-execution-semantics.md` freezes:
//!
//! ```text
//! resolve Activation inputs            (input_resolution)
//!         |
//!  reuse planning                      (activation)
//!         |
//!  assemble and materialize the view   (view_assembly)
//!         |
//!  record the Waking                   (exec_records)   <- authorization
//!         |
//!  spawn, wait, classify               (waking, terminal)
//!         |
//!  observe slots, harvest, clean up    (slot_observation, exec_records)
//!         |
//!  record the terminal group           (exec_records)
//! ```
//!
//! - [`activation`] is the effective envelope one attempt executes under, and
//!   the reuse decision that stands between a resolved input set and a Waking.
//! - [`exec_records`] holds the three execution record families and the two
//!   moments they become authoritative: the Waking alone, and the terminal
//!   group atomically.
//! - [`terminal`] classifies one attempt into the closed disposition
//!   vocabulary and the frozen detail-code registry beneath it.
//! - [`slot_observation`] reads the Summon's declared result contract off the
//!   terminal view, per slot and independently.
//! - [`waking`] is the lifecycle itself — the one place in GIWRI a process
//!   comes into being, and the only place a `SandboxSpec` is built.
//! - [`consumer_admission`] decides, from recorded facts alone, which
//!   consumer-declared Summons are admitted, and in which visit and branch.
//!
//! This is where the crate stops being able to say it is not a sandbox: it
//! composes one. The mechanism still is not here — `giwri-sandbox` owns
//! namespaces, Landlock, and process supervision, and knows nothing about
//! Wakings, views, or records. What this layer adds is the authority under
//! which that mechanism may be used at all.

//! # And afterwards: reading it all back
//!
//! Two more modules run the whole of the above backwards, because restart must
//! reconstruct unresolved work "from the exact recorded frontier" rather than
//! from a scheduler that no longer exists:
//!
//! - [`instance_recovery`] walks a reopened project through the ordinary
//!   trusted verifier and the decoders that sit beside each family's encoder,
//!   and places every Activation on one row of the inferred-state table. It
//!   writes nothing, and it fails closed on every recovered state the
//!   durability contract calls invalid. [`recorded_family`] is that same read
//!   offered one family at a time, for a caller that wants to explain one
//!   recorded fact rather than reconstruct a whole frontier.
//! - [`ambiguous`] owns the one row that cannot be read off the records alone:
//!   a Waking that never reported. The effective `ambiguous_retry` policy
//!   *recorded on that Waking* decides whether another attempt may follow, and
//!   nothing there can synthesize a terminal result to make ordinary retry
//!   policy apply instead.

//! # And underneath all of it: where the executable userspace comes from
//!
//! Everything above assumes a process can start — that `python`, a compiler, a
//! dynamic loader, or an agent CLI is *there*. Nothing above says where any of
//! it comes from, and
//! `docs/runtime-environment-and-secret-semantics.md` refuses to let that
//! happen off the record:
//!
//! ```text
//! pinned Runtime definition        (giwri-ritual)
//!         |
//! Preserve + Record RuntimeResolution   <- provider authority
//!         |
//! provider resolve / fetch / build / realize
//!         |
//! Preserve + Record RuntimeResolutionResult
//!         |
//! Runtime realization, held by this executor
//! ```
//!
//! - [`runtime_realization`] is the provider-neutral boundary: what a
//!   realization *is*, at the identity strength the provider can honestly
//!   supply, described so that no ecosystem's physical model becomes GIWRI
//!   vocabulary. [`ProviderAuthority`] is the ordering law expressed as a type.
//! - [`runtime_resolution`] holds the two record families around provider work,
//!   the two moments they become authoritative, and the executor-local reuse
//!   that keeps one successful result supporting many Wakings.
//!
//! Provider ambiguity is deliberately *not* Waking ambiguity: a resolution with
//! no result proves no workflow payload ran, so it reaches no replay decision
//! and the Summon's `ambiguous_retry` policy has no jurisdiction over it.

#[cfg(test)]
extern crate self as giwri_engine;

mod activation;
#[cfg(test)]
mod admission_conformance;
mod ambiguous;
mod bootstrap_runtime;
mod boundary_failure;
mod capture;
mod capture_walk;
pub mod consumer_admission;
mod consumer_admission_record;
mod consumer_group_records;
mod consumer_inputs;
mod consumer_record_writes;
mod engine_private_location;
mod entry_selection;
mod exec_records;
mod execution_view;
mod exhaustion_record;
mod expansion_records;
mod gather_delivery;
mod gather_population;
mod gather_resolution_record;
mod git_provenance;
mod group_stop_record;
mod harvest;
mod history_payload_refs;
mod input_resolution;
mod instance_recovery;
mod invocation_record;
mod invocation_values;
mod local_cas_reclamation;
mod loop_visit_record;
mod mapped_membership;
mod materialization_cache;
mod member_arbitration;
mod member_recovery;
mod name_acquisition;
mod observed_condition;
mod outcome_set_classification;
mod process_environment;
mod projection;
mod provenance;
mod publish;
mod publish_mutation;
mod record_encoding;
mod reserved_name_policy;
mod resource_ceilings;
mod reuse_decision;
mod reuse_key;
mod reuse_lookup;
// What a provider may ask of the history it records into. Only a provider
// adapter asks, so it is gated exactly as they are.
#[cfg(target_os = "linux")]
mod provider_history;
mod runtime_realization;
mod runtime_resolution;
mod secret_placement;
mod secret_resolution;
mod semantic_delivery;
mod settlement_staging;
mod slot_observation;
mod stdio_fragment;
mod terminal;
mod terminal_disposition;
mod typed_input_delivery;
mod view_assembly;

// The Waking lifecycle composes a sandbox, and `giwri-sandbox` provides a
// mechanism on Linux and a vocabulary everywhere. Gating by target keeps a
// non-Linux build compiling everything that is not a running process.
#[cfg(target_os = "linux")]
mod hermetic_blob_cache;
#[cfg(target_os = "linux")]
mod hermetic_provider;
#[cfg(target_os = "linux")]
mod hermetic_resolution;
// The second provider adapter's interior: where its composed command-line
// tooling is found and invoked, and what one authored source becomes when it
// is. Named for the immutable store the ecosystem realizes into rather than
// for the ecosystem, because the module list is generic executor surface.
#[cfg(target_os = "linux")]
mod hermetic_store_expression;
#[cfg(target_os = "linux")]
mod hermetic_store_resolution;
#[cfg(target_os = "linux")]
mod hermetic_store_tooling;
// Operator-invoked release of provider cache residency. It reads both
// adapters' engine-private layouts, so it is gated exactly as they are.
#[cfg(target_os = "linux")]
mod runtime_cache_reclamation;
// The per-Waking disk-backed scratch directory and the watchdog that bounds
// it: a held directory, an advisory lock and a walk, all Linux mechanisms.
#[cfg(target_os = "linux")]
mod scratch_watchdog;
// Reusable cache mounts: generations, claims, and the replay of an overlay's
// upper layer, all `flock`, `linkat` and `renameat2` — Linux mechanisms.
#[cfg(target_os = "linux")]
mod cache_mount;
#[cfg(target_os = "linux")]
pub use cache_mount::{
    CacheClaim, CacheEntry, CacheOutcome, CacheReport, CacheStore, CacheSummary, ClearOutcome,
    PruneReport,
};
#[cfg(target_os = "linux")]
mod waking;
#[cfg(all(test, target_os = "linux"))]
mod waking_cache_tests;

// The hermetic local registry the OCI provider's tests run against, and the
// O2 laws measured through it. Both speak one provider ecosystem's protocol
// deliberately, and both are named in `runtime_realization`'s exemption
// allowlist for that reason.
#[cfg(all(test, target_os = "linux"))]
mod hermetic_conformance;
#[cfg(all(test, target_os = "linux"))]
mod hermetic_registry_fixture;

// The scripted tooling the second provider adapter's tests answer from, and
// the M2.3 N2 laws measured through it. Both are named in
// `runtime_realization`'s exemption allowlist for the same reason the OCI
// pair are.
#[cfg(all(test, target_os = "linux"))]
mod hermetic_store_conformance;
#[cfg(all(test, target_os = "linux"))]
mod hermetic_store_fixture;
#[cfg(all(test, target_os = "linux"))]
mod hermetic_store_package_set_conformance;

// The M2.3 N5 proof: one generic driver, both real adapters, and the laws that
// keep the two ecosystems apart. It names both deliberately, for the same
// reason `hermetic_provider` does, and is named in `runtime_realization`'s
// exemption allowlist accordingly.
#[cfg(all(test, target_os = "linux"))]
mod provider_neutrality_conformance;

// The one project every record fixture in this crate attributes to.
#[cfg(test)]
mod attribution_fixture;

#[cfg(test)]
mod dataflow_fixture;

// The one real project/executor specimen the crate's execution-conformance
// suites share, so the launch-phase, observation-authority, and recovery
// answers are answers about the same engine rather than three harnesses.
#[cfg(all(test, target_os = "linux"))]
mod execution_specimen;

// The launch-phase taxonomy and observation-is-not-authority fixtures
// (`docs/architecture-test-contract-assessment.md` backlog items 21 and 22).
#[cfg(all(test, target_os = "linux"))]
mod launch_taxonomy_conformance;
#[cfg(all(test, target_os = "linux"))]
mod observation_authority_conformance;

// The one walk every "no durable byte holds this" claim in this crate reads
// its evidence through, so the guard against a scan that read nothing is
// stated once rather than remembered four times.
#[cfg(test)]
mod durable_scan;

#[cfg(test)]
mod runtime_fixture;

// The M2.1 least-authority conformance specimen runs real processes through the
// whole Waking lifecycle, so it lives where the lifecycle does.
#[cfg(all(test, target_os = "linux"))]
mod runtime_conformance;

// The M2.2 O6 sequel: the same repair/test/publish separation, over a real
// provider realization obtained through the hermetic registry fixture. Named
// alongside the adapter's own interior (`runtime_realization`'s exemption
// allowlist) rather than after the provider ecosystem it exercises.
#[cfg(all(test, target_os = "linux"))]
mod hermetic_least_authority_conformance;

// The M2.3 N6 counterpart: the same separation over Nix-sourced Runtimes, plus
// the containment law that is Nix's own — a cache credential the engine's `nix`
// child really read reaches no payload surface. Named beside the store
// adapter's own interior (`runtime_realization`'s exemption allowlist).
#[cfg(all(test, target_os = "linux"))]
mod hermetic_store_least_authority_conformance;

pub use activation::{
    ActivationPlan, AttemptCoordinates, OutcomeContract, OutcomeSelectors, ReuseOutcome, plan_reuse,
};
pub use ambiguous::{AmbiguousWaking, ReplayDecision, ReplayPermission};
pub use observed_condition::observed_condition_holds;
// One name, and it is this crate's own vocabulary rather than the walk's:
// `EnginePrivateLocation` says which half of a path is somebody's claim about
// where their storage is and which half is nobody's. The mechanism that
// resolves it belongs to `giwri_threshold::anchored_walk` now, and a crate
// that wants the mechanism names that crate — this one stopped being the way
// through to it. `NodeState` and `ReservedNamePolicy` stood here too, and no
// crate outside this one ever named either, so both are deleted rather than
// forwarded.
pub use bootstrap_runtime::{
    AmbientHost, BootstrapProvider, BootstrapRealization, HostObservation,
};
pub use boundary_failure::{
    BoundaryCrossing, BoundaryFailure, BoundaryFailureError, BoundaryPairError,
    record_boundary_terminal,
};
pub use capture::{
    AdmissionCaptureFailure, CaptureFailure, CaptureOutcome, CaptureRecord, HostWarning,
    ProjectAnchor, SelectionEvidence, SourceRootEvidence, capture, capture_at, capture_within,
    capture_within_at, classify_project_at,
};
pub use capture_walk::{
    Boundary, BoundaryDisposition, CaptureBoundary, CaptureError, Classification, ExcludedRoot,
    ExclusionReason, IncludedRoot, PatternOrigin, RefinedBoundary, UnmatchedPattern, WholeRoot,
    classify_root_at, preserve_anchored, preserve_root, preserve_subtree, preserve_subtree_at,
};
pub use consumer_admission_record::{
    AdmissionKind, AdmissionParts, AdmissionRecord, AdmissionRecordKey, AdmittedCondition,
    AdmittedEvidence,
};
pub use consumer_group_records::{
    GroupResultRecord, MemberClaim, MemberClaimRecord, SettlementBinding,
};
pub use consumer_inputs::{AdmittedInput, InputGuardProof};
pub use consumer_record_writes::{
    ConsumerAdmissionWrite, ConsumerFactWrite, record_consumer_admission, record_consumer_fact,
};
pub use engine_private_location::EnginePrivateLocation;
pub use entry_selection::{EntrySelectionError, EntrySelectionSource, resolve_entry_selection};
pub use exec_records::{
    ActivationFate, ActivationResolution, ActivationResolutionFacts, Basis, CaptureRetention,
    CleanupOutcome, EnvelopeCache, EnvelopeScope, EnvelopeSummary, EvidenceRetention,
    ExecutionRecordError, HarvestEvidenceError, HarvestedChange, HarvestedValue,
    ObtainedRuntimeReference, OutcomeSelectionEvidence, RecordedSlot, StdioFacts, StreamEnvelope,
    StreamFact, TerminalGroupError, UnpublishedCache, UnpublishedReason, WAKING_RECORD_SCHEMA,
    Waking, WakingAdmissions, WakingResult, WakingResultConditionFacts, WakingResultEvidence,
    WakingResultFacts, harvest_evidence, publish_staged_terminal, record_terminal, record_waking,
    recorded_slot_values, stage_terminal,
};
pub use execution_view::{
    Alias, AliasReason, ExecutionView, HarvestRoot, ObservedEntry, ResolvedCache, ResolvedScope,
    discard_tree,
};
pub use exhaustion_record::ExhaustionRecord;
pub use expansion_records::{
    ExpansionInstanceParts, ExpansionInstanceRecord, ExpansionResult, MappedOccurrenceRecord,
};
pub use gather_delivery::preserve_gather_delivery;
pub use gather_population::{GatherPopulation, MemberFate, PopulationMember};
pub use gather_resolution_record::{GatherResolutionParts, GatherResolutionRecord, GatheredMember};
pub use git_provenance::{DirtySummary, GitProvenance, HeadState, observe_git};
pub use group_stop_record::{GroupStopKey, GroupStopRecord};
pub use harvest::{
    CandidateChange, HarvestCandidate, HarvestError, harvest_candidates, harvestable_roots,
};
pub use input_resolution::{
    BoundInput, InputResolutionError, PredecessorValue, ResolvedInput, ResolvedInputSet,
    ResolvedStdin, record_resolved_inputs, resolve_inputs,
};
pub use instance_recovery::{
    ActivationFrontier, BranchRecovery, ContinuationSegment, ExecutionFrontier, FrontierState,
    RecoveryFailure, ResumedContinuation, TolerantFamily, reconstruct, reconstruct_branch,
    reconstruct_branches_from_snapshot, reconstruct_from_snapshot, recorded_family,
    tolerantly_recorded_family, unreported_wakings,
};
pub use invocation_record::InvocationValuesRecord;
pub use invocation_values::{
    ArgumentDeclaration, EffectiveInvocationValue, InvocationValueOrigin, InvocationValues,
    InvocationValuesError,
};
pub use local_cas_reclamation::{
    LocalCasReclamationCandidate, LocalCasReclamationError, LocalCasReclamationPlan,
    LocalCasReclamationReport, apply_local_cas_reclamation, plan_local_cas_reclamation,
};
pub use loop_visit_record::{
    LoopVisitKey, LoopVisitParent, LoopVisitRecord, MAX_LOOP_VISITS, PreviousLoopVisit,
};
pub use mapped_membership::decide_membership;
pub use materialization_cache::{CacheError, CacheErrorKind, CopyMechanism, MaterializationCache};
pub use member_arbitration::{GroupArbiter, MemberGate, SettlementArbitration, WakingAdmission};
pub use member_recovery::{
    MemberRecovery, MemberRecoveryError, recover_group_members, stopped_member_fate,
};
pub use process_environment::{
    EffectiveEnvironment, EffectiveVariable, EnvironmentVariableSource,
    InvocationEnvironmentSelection, secret_path_variable,
};
pub use publish::{
    Collision, DestinationEvidence, Displacement, PublicationMode, PublishAttempt,
    PublishAttemptOutcome, PublishFailure, PublishOutcome, Refusal, publish_disposition,
    publish_force, publish_merge, publish_safe, publish_safe_file,
};
pub use publish_mutation::MergeConflict;
pub use settlement_staging::{STAGING_DIRECTORY, SettlementStaging};

pub use provenance::{
    ActivationRecord, EffectiveArgumentReference, EffectiveConfigurationSnapshot,
    ExecutionContinuationRecord, GraphInstanceRecord, GraphInstanceSource, PinnedComposition,
    PinnedFill, admit_execution_continuation, admit_execution_root,
    admit_execution_root_with_invocation, source_path_spelling,
};

pub use record_encoding::RecordDecodeError;

pub use resource_ceilings::{
    CORE_FILE_BYTES, CeilingMechanism, DEFAULT_CAPTURE_LIMIT, DEFAULT_CEILING,
    DEFAULT_SCRATCH_BYTES, DEFAULT_SCRATCH_ENTRIES, DEFAULT_SHARED_MEMORY_BYTES,
    DEFAULT_SHARED_MEMORY_ENTRIES, EffectiveResourceCeilings, EnforcementStatus, ResourceDimension,
    SCRATCH_POLL_INTERVAL, ScratchBound, SharedMemoryCeiling,
};

pub use reuse_decision::{
    MissReason, ReuseAnswer, ReuseDecision, SubstitutionError, SubstitutionGroupError,
    record_substitution,
};
pub use reuse_key::{KeyedInput, REUSE_KEY_LAYOUT, ReuseKey, ReuseKeyBody};
pub use reuse_lookup::{FaultPresence, LookupFailure, Substitution, find_substitution};
pub use semantic_delivery::{
    SemanticDeliveryEncodingError, canonical_json_file_bytes, encode_process_environment_value,
};

pub use runtime_realization::{
    EnvironmentContribution, PROVIDER_TEXT_LIMIT, ProviderAuthority, ProviderFacts,
    ProviderRefusal, ProviderText, ProviderTextError, RealizationFacts, RealizationIdentity,
    RealizationStrength, RuntimeProvider, RuntimeRealization, UserspaceProjection,
};
pub use runtime_resolution::{
    HeldRuntimes, ObtainedRuntime, ProviderOperation, ProviderOperationState,
    ProviderRecoveryError, ProviderSurvey, ResolutionOutcome, ResolutionRequest,
    RuntimeAcquisition, RuntimeResolution, RuntimeResolutionError, RuntimeResolutionResult,
    SurveyedOperation, SurveyedResult, provider_operations, record_runtime_resolution,
    record_runtime_resolution_result, resolve_runtime, survey_provider_operations,
};

#[cfg(target_os = "linux")]
pub use hermetic_provider::provider_rerun;
#[cfg(target_os = "linux")]
pub use runtime_cache_reclamation::{
    Disposition as ReclamationDisposition, EVIDENCE_UNDECODABLE, GROUP_INCOMPLETE, HoldReason,
    IDENTITY_DISAGREEMENT, IN_FLIGHT_WORKSPACE, IdleThreshold, NIX_PROVIDER, NO_RECORD, NOT_IDLE,
    OCI_PROVIDER, REMOVAL_REFUSED, RESTORE_REFUSED, ReclamationEntry, ReclamationError,
    ReclamationForm, ReclamationRefusal, ReclamationReport, Reconstruction, StagedReclamation,
    TIMESTAMP_UNUSABLE, UNEXPECTED_ENTRY, WAKING_UNREPORTED, plan_reclamation, provider_cache_root,
    provider_cache_root_anchored, stage_reclamation,
};

pub use outcome_set_classification::{
    OutcomeSetClassification, OutcomeSetError, classify_outcome_set,
};
pub use projection::{ImmutableValue, ValueError};
pub use secret_placement::{
    EphemeralCaptureDirectory, EphemeralSecretDirectory, PlacementBoundary, PlacementError,
    PlacementRefusal, SANDBOX_SECRET_FACILITY, SECRET_DIRECTORY_MODE, SECRET_FILE_MODE,
    sandbox_facility_placement, sandbox_facility_root, sandbox_secret_path,
};
pub use secret_resolution::{
    DeliveredSecrets, DeliveryFailure, InvocationSecretSource, RecordedSecretDelivery,
    RecordedSecretProvenance, ResolvedSecrets, SandboxDeliveredSecrets, SecretAuthority,
    SecretDeliveryProvenance, SecretProvenance, SecretResolutionFailure, SecretSource,
    SecretUnresolved, SecretValue, deliver_secrets, deliver_secrets_into_sandbox,
    resolve_declared_secret, resolve_runtime_secrets,
};
pub use slot_observation::{
    SlotCandidate, SlotFailure, SlotObservation, SlotObservationError, observe_slots,
    observe_stream,
};
pub use terminal::{
    AttemptAuthority, AttemptOutcome, DetailCode, DispositionDetail, EvidenceShape,
    PreLaunchFailure, RecordedAttempt, SecretUnavailable, TerminalClassification, TerminalEvidence,
    classify,
};
pub use terminal_disposition::TerminalDisposition;
pub use typed_input_delivery::{
    PreparedTypedInputs, TypedDeliveryEncoding, TypedDeliveryProvenance, TypedDeliveryTarget,
    TypedInputDeliveryError, VerifiedTypedValue, VerifiedTypedValueKind,
    materialize_recorded_typed_inputs, prepare_typed_inputs,
};
pub use view_assembly::{
    AssemblyError, AssemblyErrorKind, BoundScope, CacheBinding, FailureClass,
    MaterializationSource, ViewSpec, assemble, composed_envelope_scopes,
};

#[cfg(target_os = "linux")]
pub use stdio_fragment::{StdioFragment, record_stdio_fragment};
pub use waking::{
    ActivationOutcome, Attempt, ExecutionFailure, Executor, SettlementGate, StagedOutcome,
    StreamRouting, observed_slots, retained_evidence, sandbox_spec, scope_grant,
};
