//! The stable machine error and warning codes every diagnostic maps to.
//!
//! `--json` output must carry a code a caller can branch on without parsing
//! prose, and that code must not shift silently when a diagnostic's wording
//! changes. Every mapping lives in this one module, in one exhaustive match
//! per source `Kind` enum, so that a new variant anywhere in the definition,
//! graph, normalization, or CLI error vocabularies fails to compile here
//! until it is given a stable `snake_case` code. Warnings are a sibling table
//! under the same rule: they never fail a command, but a caller branches on
//! their codes exactly the same way.

use crate::cli_error::{CliErrorKind, GiwriError};
use crate::exec_error::ExecErrorKind;
use giwri_domain::CanonicalJsonError;
use giwri_grammar::{CaptureWarningKind, DefinitionErrorKind};
use giwri_lore::LoreErrorKind;
use giwri_ritual::{ConsumerRefusalCode, GraphErrorKind, NormalizationErrorKind, TopologyReport};

/// The stable machine code for one [`GiwriError`], whichever layer produced
/// it.
#[must_use]
pub fn code(error: &GiwriError) -> &'static str {
    match error {
        GiwriError::Definition(error) => definition_code(error.kind()),
        GiwriError::Graph(error) => graph_code(error.kind()),
        GiwriError::Admission(error) => admission_code(error.code()),
        GiwriError::Normalization(error) => normalization_code(error.kind()),
        GiwriError::Cli(error) => cli_code(error.kind()),
        GiwriError::Lore(error) => lore_code(error.kind()),
        GiwriError::Exec(error) => exec_code(error.kind()),
    }
}

/// The stable machine code for one Capture narrowing warning.
#[must_use]
pub fn warning_code(kind: &CaptureWarningKind) -> &'static str {
    match kind {
        CaptureWarningKind::ExcludeRefinesEmptyCapture(_) => "exclude_refines_empty_capture",
        CaptureWarningKind::ExcludeCoveredByExclude { .. } => "exclude_covered_by_exclude",
        CaptureWarningKind::IncludeEntirelyExcluded { .. } => "include_entirely_excluded",
    }
}

/// The stable machine code for the warning raised when a chosen packaged
/// sandbox helper shadows a development build that would otherwise have
/// resolved.
pub const SANDBOX_HELPER_SHADOWED_CODE: &str = "sandbox_helper_shadowed";

/// The stable machine code for the warning naming a node the project's Capture
/// grant neither includes nor excludes.
///
/// It lives here rather than in [`warning_code`]'s exhaustive match for the
/// same reason [`SANDBOX_HELPER_SHADOWED_CODE`] does: that match is over the
/// authored `CaptureWarningKind` vocabulary, and this warning is an observation
/// of the host rather than of `giwri.toml`.
pub const CAPTURE_UNMAPPED_CODE: &str = "capture_unmapped";
/// Stable machine code for one reachable authored grant entry with no host
/// node equal to it.
pub const CAPTURE_PATTERN_UNMATCHED_CODE: &str = "capture_pattern_unmatched";

fn definition_code(kind: &DefinitionErrorKind) -> &'static str {
    match kind {
        DefinitionErrorKind::Syntax(_) => "syntax",
        DefinitionErrorKind::MissingKey => "missing_key",
        DefinitionErrorKind::UnknownKey(_) => "unknown_key",
        DefinitionErrorKind::UnexpectedType { .. } => "unexpected_type",
        DefinitionErrorKind::MalformedSchemaVersion(_) => "malformed_schema_version",
        DefinitionErrorKind::MalformedProjectIdentity(_) => "malformed_project_identity",
        DefinitionErrorKind::UnsupportedSchemaVersion(_) => "unsupported_schema_version",
        DefinitionErrorKind::SchemaNotExecutable => "schema_not_executable",
        DefinitionErrorKind::EmptyList => "empty_list",
        DefinitionErrorKind::InvalidName(_) => "invalid_name",
        DefinitionErrorKind::ReservedProducerName
        | DefinitionErrorKind::ReservedConsumerName(_) => "reserved_producer_name",
        DefinitionErrorKind::ReservedConsumerSlot(_) => "reserved_slot_name",
        DefinitionErrorKind::DuplicateProducerName => "duplicate_producer_name",
        DefinitionErrorKind::InvalidSlotReference(_) => "invalid_slot_reference",
        DefinitionErrorKind::InvalidViewPath(_) => "invalid_view_path",
        DefinitionErrorKind::InvalidCapturePattern(_) => "invalid_capture_pattern",
        DefinitionErrorKind::CaptureIncludeRequired => "capture_include_required",
        DefinitionErrorKind::ExcludeCoversReserved { .. } => "exclude_covers_reserved",
        DefinitionErrorKind::CaptureBindingOutsideGrant { .. } => "capture_binding_outside_grant",
        DefinitionErrorKind::UnknownValue { .. } => "unknown_value",
        DefinitionErrorKind::InvalidJsonShape(_) => "invalid_json_shape",
        DefinitionErrorKind::InvalidArgumentDefault(_) => "invalid_argument_default",
        DefinitionErrorKind::InvalidValueSource(_) => "invalid_value_source",
        DefinitionErrorKind::InvalidRecurrenceAnnotation(_) => "invalid_recurrence_annotation",
        DefinitionErrorKind::InvalidRouteComparison(_) => "invalid_route_comparison",
        DefinitionErrorKind::InvalidRouteAttempt(_) => "invalid_route_attempt",
        DefinitionErrorKind::InvalidRouteDetail(_) => "invalid_route_detail",
        DefinitionErrorKind::InvalidRouteRule(_) => "invalid_route_rule",
        DefinitionErrorKind::InvalidAdmissionPredicate(_) => "invalid_admission_predicate",
        DefinitionErrorKind::InvalidGateOutcome(_) => "invalid_gate_outcome",
        DefinitionErrorKind::ConflictingSummonRouting => "conflicting_summon_routing",
        DefinitionErrorKind::InvalidTypedInput(_) => "invalid_typed_input",
        DefinitionErrorKind::ShapeOnNonJsonSlot => "shape_on_non_json_slot",
        DefinitionErrorKind::ConflictingInputSource => "conflicting_input_source",
        DefinitionErrorKind::MissingInputSource => "missing_input_source",
        DefinitionErrorKind::UnexpectedSlotPath => "unexpected_slot_path",
        DefinitionErrorKind::InvalidTimeout(_) => "invalid_timeout",
        DefinitionErrorKind::CapabilitiesOnSummon => "capabilities_on_summon",
        DefinitionErrorKind::InvalidEnvironmentVariableName(_) => {
            "invalid_environment_variable_name"
        }
        DefinitionErrorKind::InvalidSecretFileName(_) => "invalid_secret_file_name",
        DefinitionErrorKind::ConflictingSecretDelivery => "conflicting_secret_delivery",
        DefinitionErrorKind::MissingSecretDelivery => "missing_secret_delivery",
        DefinitionErrorKind::DuplicateSecretReference(_) => "duplicate_secret_reference",
        DefinitionErrorKind::DuplicateSecretDeliveryTarget(_) => "duplicate_secret_delivery_target",
        DefinitionErrorKind::UndefinedGatherSlot(_) => "undefined_gather_slot",
        DefinitionErrorKind::UndefinedGatherSlotKind(_) => "undefined_gather_slot_kind",
        DefinitionErrorKind::MissingGatherPopulationSlot => "missing_gather_population_slot",
        DefinitionErrorKind::ProbabilityOutOfRange(_) => "probability_out_of_range",
        DefinitionErrorKind::UndeclaredFaultTarget(_) => "undeclared_fault_target",
        DefinitionErrorKind::DuplicateFaultTarget(_) => "duplicate_fault_target",
        DefinitionErrorKind::InvalidTrackedPath(_) => "invalid_tracked_path",
        DefinitionErrorKind::MalformedRecordReference(_) => "malformed_record_reference",
        DefinitionErrorKind::UnexpectedRecordKind { .. } => "unexpected_record_kind",
        DefinitionErrorKind::DuplicateTrackedPath { .. } => "duplicate_tracked_path",
        DefinitionErrorKind::InvalidOciReference(_) => "invalid_oci_reference",
        DefinitionErrorKind::InvalidNixInstallable(_) => "invalid_nix_installable",
        DefinitionErrorKind::ConflictingRuntimeSources => "conflicting_runtime_sources",
        DefinitionErrorKind::MissingCommandSlotPath(_) => "missing_command_slot_path",
        DefinitionErrorKind::MissingSummonKind => "missing_summon_kind",
        DefinitionErrorKind::ConflictingSummonKind => "conflicting_summon_kind",
        DefinitionErrorKind::CommandFieldOnBoundarySummon => "command_field_on_boundary_summon",
        DefinitionErrorKind::CaptureSlotCardinality => "capture_slot_cardinality",
        DefinitionErrorKind::CaptureSlotPath => "capture_slot_path",
        DefinitionErrorKind::CaptureSlotKind => "capture_slot_kind",
        DefinitionErrorKind::PublishHasSlots => "publish_has_slots",
        DefinitionErrorKind::CaptureSlotStream => "capture_slot_stream",
        DefinitionErrorKind::ConflictingSlotAdapter => "conflicting_slot_adapter",
        DefinitionErrorKind::LimitWithoutStreamAdapter => "limit_without_stream_adapter",
        DefinitionErrorKind::DuplicateStreamSlot(_) => "duplicate_stream_slot",
        DefinitionErrorKind::StreamSlotKind => "stream_slot_kind",
        DefinitionErrorKind::InvalidByteLimit(_) => "invalid_byte_limit",
        DefinitionErrorKind::StdinEvidenceSource => "stdin_evidence_source",
    }
}

fn graph_code(kind: &GraphErrorKind) -> &'static str {
    match kind {
        GraphErrorKind::DuplicateInputEntry { .. } => "duplicate_input_entry",
        GraphErrorKind::UndeclaredRuntime(_) => "undeclared_runtime",
        GraphErrorKind::UnselectedRuntime(_) => "unselected_runtime",
        GraphErrorKind::EffectfulExactReuse { .. } => "effectful_exact_reuse",
        GraphErrorKind::UndeclaredProducer(_) => "undeclared_producer",
        GraphErrorKind::UndeclaredSlot(_) => "undeclared_slot",
        GraphErrorKind::UndeclaredProjectSlot(_) => "undeclared_project_slot",
        GraphErrorKind::ExpansionIsNotAValueProducer(_) => "expansion_is_not_a_value_producer",
        GraphErrorKind::EvidenceProducerIsNotASummon(_) => "evidence_producer_is_not_a_summon",
        GraphErrorKind::InputEdgeNeverActivated { .. } => "input_edge_never_activated",
        GraphErrorKind::ResolutionInputUnavailable { .. } => "resolution_input_unavailable",
        GraphErrorKind::EvidenceInputUnavailable { .. } => "evidence_input_unavailable",
        GraphErrorKind::CollectionProducerIsNotASummon(_) => "collection_producer_is_not_a_summon",
        GraphErrorKind::CollectionSlotIsNotACollection { .. } => {
            "collection_slot_is_not_a_collection"
        }
        GraphErrorKind::TemplateIsNotASummon(_) => "template_is_not_a_summon",
        GraphErrorKind::TemplateIsABoundarySummon(_) => "template_is_a_boundary_summon",
        GraphErrorKind::UndeclaredExpansion(_) => "undeclared_expansion",
        GraphErrorKind::UndeclaredMemberSlot { .. } => "undeclared_member_slot",
        GraphErrorKind::UndeclaredSuccessor(_) => "undeclared_successor",
        GraphErrorKind::SuccessorIsAnExpansionTemplate(_) => "successor_is_an_expansion_template",
        GraphErrorKind::UndeclaredPredecessor(_) => "undeclared_predecessor",
        GraphErrorKind::UndeclaredEntry(_) => "undeclared_entry",
        GraphErrorKind::EntryIsAnExpansionTemplate(_) => "entry_is_an_expansion_template",
        GraphErrorKind::EntryHasIncomingEdge { .. } => "entry_has_incoming_edge",
        GraphErrorKind::TemplateHasIncomingEdge { .. } => "template_has_incoming_edge",
        GraphErrorKind::SilentRoot(_) => "silent_root",
        GraphErrorKind::UnreachableSummon(_) => "unreachable_summon",
        GraphErrorKind::ChantCircle(_) => "chant_circle",
        GraphErrorKind::OverlappingInputTargets { .. } => "overlapping_input_targets",
        GraphErrorKind::ContradictoryScopes { .. } => "contradictory_scopes",
        GraphErrorKind::IncoherentRefinement { .. } => "incoherent_refinement",
        GraphErrorKind::EvidenceProducerIsNotAWaking(_) => "evidence_producer_is_not_a_waking",
        GraphErrorKind::CollectionCannotBePublished(_) => "collection_cannot_be_published",
        GraphErrorKind::StdinSourceKind { .. } => "stdin_source_kind",
        GraphErrorKind::PublishAmbiguousOnNonPublishSummon => {
            "publish_ambiguous_on_non_publish_summon"
        }
        GraphErrorKind::AutomaticPublishRecovery(_) => "automatic_publish_recovery",
        GraphErrorKind::InvalidTypedControl { .. } => "invalid_typed_control",
        GraphErrorKind::RouteTargetHasNoDerivedEdge { .. } => "route_target_has_no_derived_edge",
        GraphErrorKind::InvalidRecurrence { .. } => "invalid_recurrence",
    }
}

fn admission_code(code: ConsumerRefusalCode) -> &'static str {
    match code {
        ConsumerRefusalCode::UndeclaredRuntime => "undeclared_runtime",
        ConsumerRefusalCode::UnselectedRuntime => "unselected_runtime",
        ConsumerRefusalCode::EffectfulExactReuse => "effectful_exact_reuse",
        ConsumerRefusalCode::DuplicateInput => "duplicate_input",
        ConsumerRefusalCode::DeclaredScopeConflict => "declared_scope_conflict",
        ConsumerRefusalCode::InvalidBoundary => "invalid_boundary",
        ConsumerRefusalCode::InvalidEntry => "invalid_entry",
        ConsumerRefusalCode::InvalidExpansion => "invalid_expansion",
        ConsumerRefusalCode::InvalidGather => "invalid_gather",
        ConsumerRefusalCode::InvalidGroup => "invalid_group",
        ConsumerRefusalCode::UnknownProducer => "unknown_producer",
        ConsumerRefusalCode::DuplicateProducer => "duplicate_producer",
        ConsumerRefusalCode::InvalidLoopBudget => "invalid_loop_budget",
        ConsumerRefusalCode::InvalidState => "invalid_state",
        ConsumerRefusalCode::InvalidInput => "invalid_input",
        ConsumerRefusalCode::InvalidPredicate => "invalid_predicate",
        ConsumerRefusalCode::PredicateNamesCohortMember => "predicate_names_cohort_member",
        ConsumerRefusalCode::InvalidTemplate => "invalid_template",
        ConsumerRefusalCode::InvalidGate => "invalid_gate",
        ConsumerRefusalCode::InvalidCohort => "invalid_cohort",
        ConsumerRefusalCode::ResultAlphabetTooLarge => "result_alphabet_too_large",
        ConsumerRefusalCode::TooManyAlternatives => "too_many_alternatives",
        ConsumerRefusalCode::UnsupportedValueTest => "unsupported_value_test",
        ConsumerRefusalCode::UnsupportedOptionalSource => "unsupported_optional_source",
        ConsumerRefusalCode::UnsupportedTemplate => "unsupported_template",
        ConsumerRefusalCode::UnsupportedGroupMember => "unsupported_group_member",
        ConsumerRefusalCode::UnsupportedGuardedInput => "unsupported_guarded_input",
        ConsumerRefusalCode::UnboundedCycle => "unbounded_cycle",
        ConsumerRefusalCode::MaxVisitsWithoutBackEdge => "max_visits_without_back_edge",
        ConsumerRefusalCode::BackEdgeWithoutMaxVisits => "back_edge_without_max_visits",
        ConsumerRefusalCode::BackEdgeOnNonMember => "back_edge_on_non_member",
        ConsumerRefusalCode::OverlappingLoops => "overlapping_loops",
        ConsumerRefusalCode::ParallelSiblingLoops => "parallel_sibling_loops",
        ConsumerRefusalCode::NonOptionalBackEdgeInput => "non_optional_back_edge_input",
        ConsumerRefusalCode::OuterVisitUnreachable => "outer_visit_unreachable",
        ConsumerRefusalCode::UndeliverableInput => "undeliverable_input",
        ConsumerRefusalCode::PreviousVisitUnstable => "previous_visit_unstable",
        ConsumerRefusalCode::PreviousNotAdmitted => "previous_not_admitted",
        ConsumerRefusalCode::WorkCeilingExceeded => "work_ceiling_exceeded",
        ConsumerRefusalCode::MemberReadNotUnderAll => "member_read_not_under_all",
        ConsumerRefusalCode::TemplateSlotReadOutside => "template_slot_read_outside",
        ConsumerRefusalCode::CohortOutcomesOverlap => "cohort_outcomes_overlap",
        ConsumerRefusalCode::GroupOverExpansionWithoutFailFast => {
            "group_over_expansion_without_fail_fast"
        }
        ConsumerRefusalCode::GatherOutcomesUnderFailFast => "gather_outcomes_under_fail_fast",
        ConsumerRefusalCode::EffectfulFailFastMember => "effectful_fail_fast_member",
        ConsumerRefusalCode::UnsafeFailFastMember => "unsafe_fail_fast_member",
        ConsumerRefusalCode::GroupMembersNotCoAdmitted => "group_members_not_co_admitted",
        ConsumerRefusalCode::GroupMemberAncestor => "group_member_ancestor",
        ConsumerRefusalCode::TemplateInputNotAncestor => "template_input_not_ancestor",
        ConsumerRefusalCode::ScopeNotConverged => "scope_not_converged",
        ConsumerRefusalCode::ScopesNotOnOneChain => "scopes_not_on_one_chain",
        ConsumerRefusalCode::ScopeInconsistent => "scope_inconsistent",
        ConsumerRefusalCode::UniformLiftingViolated => "uniform_lifting_violated",
        ConsumerRefusalCode::StateSpaceTooLarge => "state_space_too_large",
        ConsumerRefusalCode::UnsatisfiableAdmission => "unsatisfiable_admission",
        ConsumerRefusalCode::NonExclusiveAlternatives => "non_exclusive_alternatives",
        ConsumerRefusalCode::UndecidedOptionalInput => "undecided_optional_input",
        ConsumerRefusalCode::UndecidedBackEdgeInput => "undecided_back_edge_input",
        ConsumerRefusalCode::ExitNotExclusiveWithAgain => "exit_not_exclusive_with_again",
        ConsumerRefusalCode::AgainNamesNestedGate => "again_names_nested_gate",
        ConsumerRefusalCode::UngatedAgain => "ungated_again",
        ConsumerRefusalCode::ExitNotGated => "exit_not_gated",
        ConsumerRefusalCode::AutomaticRepublish => "automatic_republish",
        ConsumerRefusalCode::ExactReuseWithoutVaryingInput => "exact_reuse_without_varying_input",
    }
}

fn normalization_code(kind: &NormalizationErrorKind) -> &'static str {
    match kind {
        NormalizationErrorKind::UnsupportedDatetime => "unsupported_datetime",
        NormalizationErrorKind::Unrepresentable(inner) => canonical_json_code(inner),
    }
}

fn canonical_json_code(kind: &CanonicalJsonError) -> &'static str {
    match kind {
        CanonicalJsonError::NonFiniteNumber(_) => "non_finite_number",
        CanonicalJsonError::InexactInteger(_) => "inexact_integer",
        CanonicalJsonError::DuplicateMember(_) => "duplicate_member",
        CanonicalJsonError::Malformed(_) => "malformed_json",
    }
}

fn cli_code(kind: &CliErrorKind) -> &'static str {
    match kind {
        CliErrorKind::ConflictingFileArguments => "conflicting_file_arguments",
        CliErrorKind::MissingFileArgument => "missing_file_argument",
        CliErrorKind::UnreadableFile(_) => "unreadable_file",
        CliErrorKind::UnknownProducer(_) => "unknown_producer",
        CliErrorKind::UnknownConsumer(_) => "unknown_consumer",
        CliErrorKind::NoSuchEdge { .. } => "no_such_edge",
        CliErrorKind::UnknownSummon(_) => "unknown_summon",
        CliErrorKind::NonUtf8Argument => "non_utf8_argument",
        CliErrorKind::ProjectRootMissing => "project_root_missing",
        CliErrorKind::ProjectRootUnreadable(_) => "project_root_unreadable",
        CliErrorKind::PathOutsideProject => "path_outside_project",
        CliErrorKind::MalformedTrackedPath(_) => "malformed_tracked_path",
        CliErrorKind::MalformedRevisionId(_) => "malformed_revision_id",
        CliErrorKind::MalformedHistoryId { .. } => "malformed_history_id",
        CliErrorKind::InvalidRitualName(_) => "invalid_ritual_name",
        CliErrorKind::InvalidProvenanceNote(_) => "invalid_provenance_note",
        CliErrorKind::ProjectAlreadyInitialized => "project_already_initialized",
        CliErrorKind::UnwritableProjectConfiguration(_) => "unwritable_project_configuration",
        CliErrorKind::ProjectNotInitialized => "project_not_initialized",
        CliErrorKind::NoEnclosingProject => "no_enclosing_project",
        CliErrorKind::MalformedLocalConfig(_) => "malformed_local_config",
        CliErrorKind::SchemaHasNoTopology => "schema_has_no_topology",
    }
}

/// The stable code of one report a static topology carries.
pub(crate) const fn topology_report_code(report: TopologyReport) -> &'static str {
    match report {
        TopologyReport::CohortCoverageGap => "cohort_coverage_gap",
        TopologyReport::CohortCoverageUnexamined => "cohort_coverage_unexamined",
        TopologyReport::CohortUncountedResult => "cohort_uncounted_result",
        TopologyReport::CohortVacuousOutcome => "cohort_vacuous_outcome",
        TopologyReport::ContinuationOnlyOnFinalVisit => "continuation_only_on_final_visit",
        TopologyReport::SideBranchPerVisit => "side_branch_per_visit",
        TopologyReport::TimingDependentInput => "timing_dependent_input",
        TopologyReport::UnhandledExhaustion => "unhandled_exhaustion",
        TopologyReport::UnhandledFailure => "unhandled_failure",
        TopologyReport::UnhandledOutcome => "unhandled_outcome",
    }
}

fn exec_code(kind: &ExecErrorKind) -> &'static str {
    match kind {
        ExecErrorKind::UndeclaredEntry(_) => "undeclared_entry",
        ExecErrorKind::NoEntrySelected(_) => "no_entry_selected",
        ExecErrorKind::InvalidEntryName(_) => "invalid_entry_name",
        ExecErrorKind::UndecidableProducer(_) => "undecidable_producer",
        ExecErrorKind::UnsupportedExecution(_) => "unsupported_execution",
        ExecErrorKind::GraphUnorderable(_) => "graph_unorderable",
        ExecErrorKind::UnsupportedEvidenceInput { .. } => "unsupported_evidence_input",
        ExecErrorKind::UnsupportedCollectionInput { .. } => "unsupported_collection_input",
        ExecErrorKind::UnavailableSourceValue { .. } => "unavailable_source_value",
        ExecErrorKind::GraphInstanceAdmission(_) => "graph_instance_admission",
        ExecErrorKind::ExecutionProvenance(_) => "execution_provenance_failed",
        ExecErrorKind::RitualRevisionAssociation(_) => "ritual_revision_association_failed",
        ExecErrorKind::RitualRevisionAssociationChoiceRequired(_) => {
            "ritual_revision_association_choice_required"
        }
        ExecErrorKind::RitualRevisionAssociationCancelled => {
            "ritual_revision_association_cancelled"
        }
        ExecErrorKind::InputResolution(_) => "input_resolution_failed",
        ExecErrorKind::InputConflicted(_) => "input_conflicted",
        ExecErrorKind::BoundaryTerminal(_) => "boundary_terminal_unrecorded",
        ExecErrorKind::ExecutionStaging(_) => "execution_staging_failed",
        ExecErrorKind::ExecutionRuntimeUnavailable(_) => "execution_runtime_unavailable",
        ExecErrorKind::ExecutionReuseLookup(_) => "execution_reuse_lookup_failed",
        ExecErrorKind::ExecutionAuthorization(_) => "execution_authorization_failed",
        ExecErrorKind::ExecutionSubstitution(_) => "execution_substitution_failed",
        ExecErrorKind::ExecutionUnobserved(_) => "execution_unobserved",
        ExecErrorKind::EventStream(_) => "event_stream_unwritable",
        ExecErrorKind::SandboxUnavailable(_) => "sandbox_unavailable",
        ExecErrorKind::SandboxHelperUnauthenticated(_) => "sandbox_helper_unauthenticated",
        ExecErrorKind::SandboxHelperUnconfined { .. } => "sandbox_helper_unconfined",
        ExecErrorKind::CaptureRefinement(_) => "capture_refinement_refused",
        ExecErrorKind::CaptureObservation(_) => "capture_observation_failed",
        ExecErrorKind::CaptureEncoding(_) => "capture_encoding_failed",
        ExecErrorKind::CaptureStorage(_) => "capture_storage_failed",
        ExecErrorKind::CaptureDisplacedRoot(_) => "capture_displaced_root",
        ExecErrorKind::CaptureUnmappedRefused(_) => "capture_unmapped_refused",
        ExecErrorKind::PublishSource(_) => "publish_source_failed",
        ExecErrorKind::PublishDestination(_) => "publish_destination_failed",
        ExecErrorKind::PublishEncoding(_) => "publish_encoding_failed",
        ExecErrorKind::PublishStorage(_) => "publish_storage_failed",
        ExecErrorKind::PublishUnrecorded(_) => "publish_unrecorded_effect",
        ExecErrorKind::PublishModeUsage(_) => "publish_mode_usage",
        ExecErrorKind::UnpublishableContentKind(_) => "unpublishable_content_kind",
        ExecErrorKind::MalformedContentRef { .. } => "malformed_content_ref",
        ExecErrorKind::MalformedObservationId { .. } => "malformed_observation_id",
        ExecErrorKind::MalformedRuntimeResolutionId { .. } => "malformed_runtime_resolution_id",
        ExecErrorKind::MalformedGraphInstanceId { .. } => "malformed_graph_instance_id",
        ExecErrorKind::UnknownWaking(_) => "unknown_waking",
        ExecErrorKind::UnknownActivation(_) => "unknown_activation",
        ExecErrorKind::UnknownRuntimeResolution(_) => "unknown_runtime_resolution",
        ExecErrorKind::UnknownGraphInstance(_) => "unknown_graph_instance",
        ExecErrorKind::MalformedSecretSelection(_) => "malformed_secret_selection",
        ExecErrorKind::InvocationArgument(_) => "invocation_argument_refused",
        ExecErrorKind::RecordKindMismatch { .. } => "record_kind_mismatch",
        ExecErrorKind::ActivationNotConflicted { .. } => "activation_not_conflicted",
        ExecErrorKind::ActivationNotBoundary { .. } => "activation_not_boundary",
        ExecErrorKind::UnreadableRecordedHistory(_) => "unreadable_recorded_history",
        ExecErrorKind::Storage(_) => "unwritable_engine_substrate",
        ExecErrorKind::IdleThresholdRefused(_) => "reclaim_idle_threshold_refused",
        ExecErrorKind::RegistryBusy(_) => "reclaim_registry_busy",
        ExecErrorKind::ReclaimHistoryUnreadable(_) => "reclaim_history_unreadable",
        ExecErrorKind::ReclaimUnsynchronized(_) => "reclaim_unsynchronized",
        ExecErrorKind::ReclaimObjectsRefused(_) => "reclaim_objects_refused",
    }
}

/// The stable machine code for one history-facade rejection.
///
/// This is a delegation rather than a table. A `LoreErrorKind` may carry a
/// storage or history rejection whole, and those two taxonomies state their own
/// codes beside their own variants — so a second table here would be a second
/// opinion about what `cross_grimoire_parent` is called, and the two would drift
/// the first time either enumeration grew. The exhaustive match that forces a
/// new variant to be given a code still exists; it lives with the variant.
fn lore_code(kind: &LoreErrorKind) -> &'static str {
    kind.code()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_error::CliError;
    use giwri_grammar::{DefinitionError, Name};
    use giwri_ritual::GraphError;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    /// A Runtime's declared secret requirements have their own rejections, and
    /// therefore their own stable codes.
    #[test]
    fn every_secret_requirement_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (
                DefinitionErrorKind::InvalidEnvironmentVariableName(
                    giwri_grammar::EnvironmentVariableNameError::Empty,
                ),
                "invalid_environment_variable_name",
            ),
            (
                DefinitionErrorKind::InvalidSecretFileName(
                    giwri_grammar::SecretFileNameError::Separator,
                ),
                "invalid_secret_file_name",
            ),
            (
                DefinitionErrorKind::ConflictingSecretDelivery,
                "conflicting_secret_delivery",
            ),
            (
                DefinitionErrorKind::MissingSecretDelivery,
                "missing_secret_delivery",
            ),
            (
                DefinitionErrorKind::DuplicateSecretReference(name("a")),
                "duplicate_secret_reference",
            ),
            (
                DefinitionErrorKind::DuplicateSecretDeliveryTarget("KEY".to_owned()),
                "duplicate_secret_delivery_target",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Definition(DefinitionError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// The one-way STDIO boundary's own rejections, each with its own stable
    /// code so a machine reader can route on which mistake was made rather
    /// than on prose.
    #[test]
    fn every_stdio_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (
                DefinitionErrorKind::CaptureSlotStream,
                "capture_slot_stream",
            ),
            (
                DefinitionErrorKind::ConflictingSlotAdapter,
                "conflicting_slot_adapter",
            ),
            (
                DefinitionErrorKind::LimitWithoutStreamAdapter,
                "limit_without_stream_adapter",
            ),
            (
                DefinitionErrorKind::DuplicateStreamSlot(giwri_grammar::StreamName::Stdout),
                "duplicate_stream_slot",
            ),
            (DefinitionErrorKind::StreamSlotKind, "stream_slot_kind"),
            (
                DefinitionErrorKind::InvalidByteLimit(giwri_grammar::ByteLimitError::ZeroCount),
                "invalid_byte_limit",
            ),
            (
                DefinitionErrorKind::StdinEvidenceSource,
                "stdin_evidence_source",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Definition(DefinitionError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }

        let unroutable = GiwriError::Graph(GraphError::new(
            "ritual.summon.b.stdin.from",
            giwri_ritual::GraphErrorKind::StdinSourceKind {
                reference: giwri_grammar::SlotRef::parse("a.out").unwrap(),
                kind: giwri_grammar::SlotKind::Tree,
            },
        ));
        assert_eq!(code(&unroutable), "stdin_source_kind");
    }

    #[test]
    // The vocabulary is exhaustive by construction: one row per kind, so the
    // length is the size of the enumeration rather than a function doing too
    // much. The same allowance the schema table takes, for the same reason.
    #[allow(clippy::too_many_lines)]
    fn every_definition_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (DefinitionErrorKind::Syntax(String::new()), "syntax"),
            (DefinitionErrorKind::MissingKey, "missing_key"),
            (
                DefinitionErrorKind::CaptureIncludeRequired,
                "capture_include_required",
            ),
            (
                DefinitionErrorKind::ExcludeCoversReserved {
                    exclude: String::new(),
                    reserved: String::new(),
                },
                "exclude_covers_reserved",
            ),
            (
                DefinitionErrorKind::CaptureBindingOutsideGrant {
                    path: "rituals/ci.toml".to_owned(),
                },
                "capture_binding_outside_grant",
            ),
            (
                DefinitionErrorKind::UnknownKey(String::new()),
                "unknown_key",
            ),
            (
                DefinitionErrorKind::UnexpectedType {
                    expected: "a table",
                    found: "integer",
                },
                "unexpected_type",
            ),
            (
                DefinitionErrorKind::MalformedSchemaVersion(
                    giwri_grammar::SchemaVersionError::ComponentCount,
                ),
                "malformed_schema_version",
            ),
            (
                DefinitionErrorKind::MalformedProjectIdentity(
                    giwri_domain::ProjectIdError::NotVersion7,
                ),
                "malformed_project_identity",
            ),
            (
                DefinitionErrorKind::SchemaNotExecutable,
                "schema_not_executable",
            ),
            (
                DefinitionErrorKind::UnsupportedSchemaVersion("0.0.2".to_owned()),
                "unsupported_schema_version",
            ),
            (DefinitionErrorKind::EmptyList, "empty_list"),
            (
                DefinitionErrorKind::InvalidName(giwri_grammar::NameError::Empty),
                "invalid_name",
            ),
            (
                DefinitionErrorKind::ReservedProducerName,
                "reserved_producer_name",
            ),
            (
                DefinitionErrorKind::ReservedConsumerName(
                    giwri_grammar::Name::new("expansion").unwrap(),
                ),
                "reserved_producer_name",
            ),
            (
                DefinitionErrorKind::ReservedConsumerSlot(
                    giwri_grammar::Name::new("state").unwrap(),
                ),
                "reserved_slot_name",
            ),
            (
                DefinitionErrorKind::DuplicateProducerName,
                "duplicate_producer_name",
            ),
            (
                DefinitionErrorKind::InvalidSlotReference(
                    giwri_grammar::SlotRefError::MissingSeparator,
                ),
                "invalid_slot_reference",
            ),
            (
                DefinitionErrorKind::InvalidViewPath(giwri_grammar::ViewPathError::Relative),
                "invalid_view_path",
            ),
            (
                DefinitionErrorKind::InvalidCapturePattern(
                    giwri_grammar::CapturePatternError::Empty,
                ),
                "invalid_capture_pattern",
            ),
            (
                DefinitionErrorKind::UnknownValue {
                    value: String::new(),
                    expected: "",
                },
                "unknown_value",
            ),
            (
                DefinitionErrorKind::InvalidJsonShape(String::new()),
                "invalid_json_shape",
            ),
            (
                DefinitionErrorKind::InvalidArgumentDefault(String::new()),
                "invalid_argument_default",
            ),
            (
                DefinitionErrorKind::InvalidValueSource(
                    giwri_grammar::ValueSourceError::Malformed(
                        giwri_grammar::SlotRefError::MissingSeparator,
                    ),
                ),
                "invalid_value_source",
            ),
            (
                DefinitionErrorKind::InvalidRecurrenceAnnotation(String::new()),
                "invalid_recurrence_annotation",
            ),
            (
                DefinitionErrorKind::InvalidRouteComparison(String::new()),
                "invalid_route_comparison",
            ),
            (
                DefinitionErrorKind::InvalidRouteAttempt(String::new()),
                "invalid_route_attempt",
            ),
            (
                DefinitionErrorKind::InvalidRouteDetail(String::new()),
                "invalid_route_detail",
            ),
            (
                DefinitionErrorKind::InvalidRouteRule(String::new()),
                "invalid_route_rule",
            ),
            (
                DefinitionErrorKind::InvalidAdmissionPredicate(String::new()),
                "invalid_admission_predicate",
            ),
            (
                DefinitionErrorKind::InvalidGateOutcome(String::new()),
                "invalid_gate_outcome",
            ),
            (
                DefinitionErrorKind::ConflictingSummonRouting,
                "conflicting_summon_routing",
            ),
            (
                DefinitionErrorKind::InvalidTypedInput(String::new()),
                "invalid_typed_input",
            ),
            (
                DefinitionErrorKind::ShapeOnNonJsonSlot,
                "shape_on_non_json_slot",
            ),
            (
                DefinitionErrorKind::ConflictingInputSource,
                "conflicting_input_source",
            ),
            (
                DefinitionErrorKind::MissingInputSource,
                "missing_input_source",
            ),
            (
                DefinitionErrorKind::UnexpectedSlotPath,
                "unexpected_slot_path",
            ),
            (
                DefinitionErrorKind::InvalidTimeout(
                    giwri_grammar::AuthoredDurationError::MissingUnit,
                ),
                "invalid_timeout",
            ),
            (
                DefinitionErrorKind::CapabilitiesOnSummon,
                "capabilities_on_summon",
            ),
            (
                DefinitionErrorKind::ProbabilityOutOfRange(1.5),
                "probability_out_of_range",
            ),
            (
                DefinitionErrorKind::UndeclaredFaultTarget(name("a")),
                "undeclared_fault_target",
            ),
            (
                DefinitionErrorKind::DuplicateFaultTarget(name("a")),
                "duplicate_fault_target",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Definition(DefinitionError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// The project-binding surface's own rejections: a `giwri.toml` alias
    /// naming a document and the durable history identities it consumes.
    #[test]
    fn every_project_binding_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (
                DefinitionErrorKind::InvalidTrackedPath(
                    giwri_domain::LogicalPath::new("/absolute").unwrap_err(),
                ),
                "invalid_tracked_path",
            ),
            (
                DefinitionErrorKind::MalformedRecordReference(
                    "not-an-identity"
                        .parse::<giwri_domain::RecordId>()
                        .unwrap_err(),
                ),
                "malformed_record_reference",
            ),
            (
                DefinitionErrorKind::UnexpectedRecordKind {
                    expected: giwri_domain::RecordKind::Grimoire,
                    found: giwri_domain::RecordKind::Bloodline,
                },
                "unexpected_record_kind",
            ),
            (
                DefinitionErrorKind::DuplicateTrackedPath {
                    path: String::new(),
                    claimed: String::new(),
                },
                "duplicate_tracked_path",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Definition(DefinitionError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// Every way a Runtime's declared `source` can be refused: a malformed
    /// OCI reference (Milestone 2.2 O1), an installable GIWRI cannot carry to
    /// Nix, and a table naming both provider tags at once (Milestone 2.3 N1).
    #[test]
    fn every_runtime_source_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (
                DefinitionErrorKind::InvalidOciReference(giwri_grammar::OciReferenceError::Empty),
                "invalid_oci_reference",
            ),
            (
                DefinitionErrorKind::InvalidNixInstallable(
                    giwri_grammar::NixInstallableError::OptionLike,
                ),
                "invalid_nix_installable",
            ),
            (
                DefinitionErrorKind::ConflictingRuntimeSources,
                "conflicting_runtime_sources",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Definition(DefinitionError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// The boundary-Summon surface's own refusals, each with the code an
    /// operator's tooling matches on.
    #[test]
    fn every_boundary_summon_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (
                DefinitionErrorKind::MissingCommandSlotPath(name("report")),
                "missing_command_slot_path",
            ),
            (
                DefinitionErrorKind::MissingSummonKind,
                "missing_summon_kind",
            ),
            (
                DefinitionErrorKind::ConflictingSummonKind,
                "conflicting_summon_kind",
            ),
            (
                DefinitionErrorKind::CommandFieldOnBoundarySummon,
                "command_field_on_boundary_summon",
            ),
            (
                DefinitionErrorKind::CaptureSlotCardinality,
                "capture_slot_cardinality",
            ),
            (DefinitionErrorKind::CaptureSlotPath, "capture_slot_path"),
            (DefinitionErrorKind::CaptureSlotKind, "capture_slot_kind"),
            (DefinitionErrorKind::PublishHasSlots, "publish_has_slots"),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Definition(DefinitionError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// The two graph-level refusals boundary Summons add.
    #[test]
    fn every_boundary_summon_graph_error_kind_has_a_stable_code() {
        let cases: &[(GraphErrorKind, &str)] = &[
            (
                GraphErrorKind::EvidenceProducerIsNotAWaking(name("snapshot")),
                "evidence_producer_is_not_a_waking",
            ),
            (
                GraphErrorKind::CollectionCannotBePublished(
                    giwri_grammar::SlotRef::parse("a.b").unwrap(),
                ),
                "collection_cannot_be_published",
            ),
            (
                GraphErrorKind::PublishAmbiguousOnNonPublishSummon,
                "publish_ambiguous_on_non_publish_summon",
            ),
            (
                GraphErrorKind::AutomaticPublishRecovery(name("retry")),
                "automatic_publish_recovery",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Graph(GraphError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// The V0.0.1 authored Gather surface's document-shape errors.
    #[test]
    fn every_gather_shape_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (
                DefinitionErrorKind::UndefinedGatherSlot(name("a")),
                "undefined_gather_slot",
            ),
            (
                DefinitionErrorKind::UndefinedGatherSlotKind(giwri_grammar::SlotKind::File),
                "undefined_gather_slot_kind",
            ),
            (
                DefinitionErrorKind::MissingGatherPopulationSlot,
                "missing_gather_population_slot",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Definition(DefinitionError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    #[test]
    fn every_reference_resolution_graph_error_kind_has_a_stable_code() {
        let reference = giwri_grammar::SlotRef::parse("a.b").unwrap();
        let cases: &[(GraphErrorKind, &str)] = &[
            (
                GraphErrorKind::DuplicateInputEntry {
                    declared_at: String::new(),
                },
                "duplicate_input_entry",
            ),
            (
                GraphErrorKind::UndeclaredRuntime(name("agent")),
                "undeclared_runtime",
            ),
            (
                GraphErrorKind::UnselectedRuntime(name("a")),
                "unselected_runtime",
            ),
            (
                GraphErrorKind::EffectfulExactReuse {
                    summon: name("a"),
                    runtime: name("net"),
                },
                "effectful_exact_reuse",
            ),
            (
                GraphErrorKind::UndeclaredProducer(name("a")),
                "undeclared_producer",
            ),
            (
                GraphErrorKind::UndeclaredSlot(reference.clone()),
                "undeclared_slot",
            ),
            (
                GraphErrorKind::UndeclaredProjectSlot(name("a")),
                "undeclared_project_slot",
            ),
            (
                GraphErrorKind::ExpansionIsNotAValueProducer(reference.clone()),
                "expansion_is_not_a_value_producer",
            ),
            (
                GraphErrorKind::EvidenceProducerIsNotASummon(name("a")),
                "evidence_producer_is_not_a_summon",
            ),
            (
                GraphErrorKind::CollectionProducerIsNotASummon(name("a")),
                "collection_producer_is_not_a_summon",
            ),
            (
                GraphErrorKind::CollectionSlotIsNotACollection {
                    reference: reference.clone(),
                    kind: giwri_grammar::SlotKind::File,
                },
                "collection_slot_is_not_a_collection",
            ),
            (
                GraphErrorKind::TemplateIsNotASummon(name("a")),
                "template_is_not_a_summon",
            ),
            (
                GraphErrorKind::TemplateIsABoundarySummon(name("a")),
                "template_is_a_boundary_summon",
            ),
            (
                GraphErrorKind::UndeclaredExpansion(name("a")),
                "undeclared_expansion",
            ),
            (
                GraphErrorKind::UndeclaredMemberSlot {
                    template: name("a"),
                    slot: name("b"),
                },
                "undeclared_member_slot",
            ),
            (
                GraphErrorKind::InvalidTypedControl {
                    reason: "test".to_owned(),
                },
                "invalid_typed_control",
            ),
            (
                GraphErrorKind::RouteTargetHasNoDerivedEdge {
                    source: name("a"),
                    target: name("b"),
                },
                "route_target_has_no_derived_edge",
            ),
            (
                GraphErrorKind::InvalidRecurrence {
                    reason: "test".to_owned(),
                },
                "invalid_recurrence",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Graph(GraphError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    #[test]
    fn every_graph_shape_error_kind_has_a_stable_code() {
        let reference = giwri_grammar::SlotRef::parse("a.b").unwrap();
        let cases: &[(GraphErrorKind, &str)] = &[
            (
                GraphErrorKind::UndeclaredSuccessor(name("a")),
                "undeclared_successor",
            ),
            (
                GraphErrorKind::SuccessorIsAnExpansionTemplate(name("a")),
                "successor_is_an_expansion_template",
            ),
            (
                GraphErrorKind::UndeclaredPredecessor(name("a")),
                "undeclared_predecessor",
            ),
            (
                GraphErrorKind::UndeclaredEntry(name("a")),
                "undeclared_entry",
            ),
            (
                GraphErrorKind::EntryIsAnExpansionTemplate(name("a")),
                "entry_is_an_expansion_template",
            ),
            (
                GraphErrorKind::EntryHasIncomingEdge {
                    entry: name("a"),
                    producer: name("b"),
                },
                "entry_has_incoming_edge",
            ),
            (
                GraphErrorKind::TemplateHasIncomingEdge {
                    template: name("a"),
                    producer: name("b"),
                },
                "template_has_incoming_edge",
            ),
            (GraphErrorKind::SilentRoot(name("a")), "silent_root"),
            (
                GraphErrorKind::UnreachableSummon(name("a")),
                "unreachable_summon",
            ),
            (GraphErrorKind::ChantCircle(vec![]), "chant_circle"),
            (
                GraphErrorKind::InputEdgeNeverActivated {
                    producer: name("a"),
                    consumer: name("b"),
                },
                "input_edge_never_activated",
            ),
            (
                GraphErrorKind::ResolutionInputUnavailable {
                    reference: reference.clone(),
                    disposition: giwri_grammar::Disposition::ContractFailed,
                },
                "resolution_input_unavailable",
            ),
            (
                GraphErrorKind::EvidenceInputUnavailable {
                    reference,
                    disposition: giwri_grammar::Disposition::Resolved,
                },
                "evidence_input_unavailable",
            ),
            (
                GraphErrorKind::OverlappingInputTargets {
                    first: giwri_grammar::ViewPath::new("/a").unwrap(),
                    second: giwri_grammar::ViewPath::new("/b").unwrap(),
                },
                "overlapping_input_targets",
            ),
            (
                GraphErrorKind::ContradictoryScopes {
                    path: giwri_grammar::ViewPath::new("/a").unwrap(),
                    declared_at: String::new(),
                },
                "contradictory_scopes",
            ),
            (
                GraphErrorKind::IncoherentRefinement {
                    broad: giwri_grammar::BindingKind::Create,
                    broad_path: giwri_grammar::ViewPath::new("/a").unwrap(),
                    narrow: giwri_grammar::BindingKind::Edit,
                    narrow_path: giwri_grammar::ViewPath::new("/a/b").unwrap(),
                },
                "incoherent_refinement",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Graph(GraphError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive table of admission refusals"
    )]
    fn every_admission_refusal_has_a_stable_code() {
        let cases = [
            (ConsumerRefusalCode::UndeclaredRuntime, "undeclared_runtime"),
            (ConsumerRefusalCode::UnselectedRuntime, "unselected_runtime"),
            (
                ConsumerRefusalCode::EffectfulExactReuse,
                "effectful_exact_reuse",
            ),
            (ConsumerRefusalCode::DuplicateInput, "duplicate_input"),
            (
                ConsumerRefusalCode::DeclaredScopeConflict,
                "declared_scope_conflict",
            ),
            (ConsumerRefusalCode::InvalidBoundary, "invalid_boundary"),
            (ConsumerRefusalCode::InvalidEntry, "invalid_entry"),
            (ConsumerRefusalCode::InvalidExpansion, "invalid_expansion"),
            (ConsumerRefusalCode::InvalidGather, "invalid_gather"),
            (ConsumerRefusalCode::InvalidGroup, "invalid_group"),
            (ConsumerRefusalCode::UnknownProducer, "unknown_producer"),
            (ConsumerRefusalCode::DuplicateProducer, "duplicate_producer"),
            (
                ConsumerRefusalCode::InvalidLoopBudget,
                "invalid_loop_budget",
            ),
            (ConsumerRefusalCode::InvalidState, "invalid_state"),
            (ConsumerRefusalCode::InvalidInput, "invalid_input"),
            (ConsumerRefusalCode::InvalidPredicate, "invalid_predicate"),
            (
                ConsumerRefusalCode::PredicateNamesCohortMember,
                "predicate_names_cohort_member",
            ),
            (ConsumerRefusalCode::InvalidTemplate, "invalid_template"),
            (ConsumerRefusalCode::InvalidGate, "invalid_gate"),
            (ConsumerRefusalCode::InvalidCohort, "invalid_cohort"),
            (
                ConsumerRefusalCode::ResultAlphabetTooLarge,
                "result_alphabet_too_large",
            ),
            (
                ConsumerRefusalCode::TooManyAlternatives,
                "too_many_alternatives",
            ),
            (
                ConsumerRefusalCode::UnsupportedValueTest,
                "unsupported_value_test",
            ),
            (
                ConsumerRefusalCode::UnsupportedOptionalSource,
                "unsupported_optional_source",
            ),
            (
                ConsumerRefusalCode::UnsupportedTemplate,
                "unsupported_template",
            ),
            (
                ConsumerRefusalCode::UnsupportedGroupMember,
                "unsupported_group_member",
            ),
            (
                ConsumerRefusalCode::UnsupportedGuardedInput,
                "unsupported_guarded_input",
            ),
            (ConsumerRefusalCode::UnboundedCycle, "unbounded_cycle"),
            (
                ConsumerRefusalCode::MaxVisitsWithoutBackEdge,
                "max_visits_without_back_edge",
            ),
            (
                ConsumerRefusalCode::BackEdgeWithoutMaxVisits,
                "back_edge_without_max_visits",
            ),
            (
                ConsumerRefusalCode::BackEdgeOnNonMember,
                "back_edge_on_non_member",
            ),
            (ConsumerRefusalCode::OverlappingLoops, "overlapping_loops"),
            (
                ConsumerRefusalCode::ParallelSiblingLoops,
                "parallel_sibling_loops",
            ),
            (
                ConsumerRefusalCode::NonOptionalBackEdgeInput,
                "non_optional_back_edge_input",
            ),
            (
                ConsumerRefusalCode::OuterVisitUnreachable,
                "outer_visit_unreachable",
            ),
            (
                ConsumerRefusalCode::UndeliverableInput,
                "undeliverable_input",
            ),
            (
                ConsumerRefusalCode::PreviousVisitUnstable,
                "previous_visit_unstable",
            ),
            (
                ConsumerRefusalCode::PreviousNotAdmitted,
                "previous_not_admitted",
            ),
            (
                ConsumerRefusalCode::WorkCeilingExceeded,
                "work_ceiling_exceeded",
            ),
            (
                ConsumerRefusalCode::MemberReadNotUnderAll,
                "member_read_not_under_all",
            ),
            (
                ConsumerRefusalCode::TemplateSlotReadOutside,
                "template_slot_read_outside",
            ),
            (
                ConsumerRefusalCode::CohortOutcomesOverlap,
                "cohort_outcomes_overlap",
            ),
            (
                ConsumerRefusalCode::GroupOverExpansionWithoutFailFast,
                "group_over_expansion_without_fail_fast",
            ),
            (
                ConsumerRefusalCode::GatherOutcomesUnderFailFast,
                "gather_outcomes_under_fail_fast",
            ),
            (
                ConsumerRefusalCode::EffectfulFailFastMember,
                "effectful_fail_fast_member",
            ),
            (
                ConsumerRefusalCode::UnsafeFailFastMember,
                "unsafe_fail_fast_member",
            ),
            (
                ConsumerRefusalCode::GroupMembersNotCoAdmitted,
                "group_members_not_co_admitted",
            ),
            (
                ConsumerRefusalCode::GroupMemberAncestor,
                "group_member_ancestor",
            ),
            (
                ConsumerRefusalCode::TemplateInputNotAncestor,
                "template_input_not_ancestor",
            ),
            (
                ConsumerRefusalCode::ScopeNotConverged,
                "scope_not_converged",
            ),
            (
                ConsumerRefusalCode::ScopesNotOnOneChain,
                "scopes_not_on_one_chain",
            ),
            (ConsumerRefusalCode::ScopeInconsistent, "scope_inconsistent"),
            (
                ConsumerRefusalCode::UniformLiftingViolated,
                "uniform_lifting_violated",
            ),
            (
                ConsumerRefusalCode::StateSpaceTooLarge,
                "state_space_too_large",
            ),
            (
                ConsumerRefusalCode::UnsatisfiableAdmission,
                "unsatisfiable_admission",
            ),
            (
                ConsumerRefusalCode::NonExclusiveAlternatives,
                "non_exclusive_alternatives",
            ),
            (
                ConsumerRefusalCode::UndecidedOptionalInput,
                "undecided_optional_input",
            ),
            (
                ConsumerRefusalCode::UndecidedBackEdgeInput,
                "undecided_back_edge_input",
            ),
            (
                ConsumerRefusalCode::ExitNotExclusiveWithAgain,
                "exit_not_exclusive_with_again",
            ),
            (
                ConsumerRefusalCode::AgainNamesNestedGate,
                "again_names_nested_gate",
            ),
            (ConsumerRefusalCode::UngatedAgain, "ungated_again"),
            (ConsumerRefusalCode::ExitNotGated, "exit_not_gated"),
            (
                ConsumerRefusalCode::AutomaticRepublish,
                "automatic_republish",
            ),
            (
                ConsumerRefusalCode::ExactReuseWithoutVaryingInput,
                "exact_reuse_without_varying_input",
            ),
        ];
        for (code, expected) in cases {
            assert_eq!(admission_code(code), expected);
        }
        let distinct: std::collections::BTreeSet<_> = cases.iter().map(|(_, code)| *code).collect();
        assert_eq!(distinct.len(), cases.len());
    }

    #[test]
    fn every_normalization_error_kind_has_a_stable_code() {
        let cases: &[(NormalizationErrorKind, &str)] = &[
            (
                NormalizationErrorKind::UnsupportedDatetime,
                "unsupported_datetime",
            ),
            (
                NormalizationErrorKind::Unrepresentable(CanonicalJsonError::NonFiniteNumber(
                    f64::INFINITY,
                )),
                "non_finite_number",
            ),
            (
                NormalizationErrorKind::Unrepresentable(CanonicalJsonError::InexactInteger(1)),
                "inexact_integer",
            ),
            (
                NormalizationErrorKind::Unrepresentable(CanonicalJsonError::DuplicateMember(
                    String::new(),
                )),
                "duplicate_member",
            ),
            (
                NormalizationErrorKind::Unrepresentable(CanonicalJsonError::Malformed(
                    String::new(),
                )),
                "malformed_json",
            ),
        ];
        let text = concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n",
        );
        let rejected: GiwriError = giwri_ritual::DocumentIdentity::compute(text)
            .unwrap_err()
            .into();
        assert_eq!(code(&rejected), "unsupported_datetime");

        for (kind, expected) in cases {
            assert_eq!((kind, normalization_code(kind)), (kind, *expected));
        }
    }

    #[test]
    fn every_cli_error_kind_has_a_stable_code() {
        let cases: &[(CliErrorKind, &str)] = &[
            (
                CliErrorKind::ConflictingFileArguments,
                "conflicting_file_arguments",
            ),
            (CliErrorKind::MissingFileArgument, "missing_file_argument"),
            (
                CliErrorKind::UnreadableFile(String::new()),
                "unreadable_file",
            ),
            (
                CliErrorKind::UnknownProducer(String::new()),
                "unknown_producer",
            ),
            (
                CliErrorKind::UnknownConsumer(String::new()),
                "unknown_consumer",
            ),
            (
                CliErrorKind::NoSuchEdge {
                    producer: String::new(),
                    consumer: String::new(),
                },
                "no_such_edge",
            ),
            (CliErrorKind::UnknownSummon(String::new()), "unknown_summon"),
            (CliErrorKind::NonUtf8Argument, "non_utf8_argument"),
            (CliErrorKind::ProjectRootMissing, "project_root_missing"),
            (
                CliErrorKind::ProjectRootUnreadable(String::new()),
                "project_root_unreadable",
            ),
            (CliErrorKind::PathOutsideProject, "path_outside_project"),
            (
                CliErrorKind::MalformedTrackedPath(giwri_domain::LogicalPath::new("").unwrap_err()),
                "malformed_tracked_path",
            ),
            (
                CliErrorKind::MalformedRevisionId(
                    "not-an-identity"
                        .parse::<giwri_domain::RecordId>()
                        .unwrap_err(),
                ),
                "malformed_revision_id",
            ),
            (
                CliErrorKind::InvalidRitualName(giwri_grammar::Name::new("").unwrap_err()),
                "invalid_ritual_name",
            ),
            (
                CliErrorKind::InvalidProvenanceNote(
                    giwri_domain::OperationMessage::new("").unwrap_err(),
                ),
                "invalid_provenance_note",
            ),
            (
                CliErrorKind::ProjectAlreadyInitialized,
                "project_already_initialized",
            ),
            (
                CliErrorKind::UnwritableProjectConfiguration(String::new()),
                "unwritable_project_configuration",
            ),
            (
                CliErrorKind::ProjectNotInitialized,
                "project_not_initialized",
            ),
            (CliErrorKind::NoEnclosingProject, "no_enclosing_project"),
            (
                CliErrorKind::MalformedLocalConfig(String::new()),
                "malformed_local_config",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Cli(CliError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// Every facade rejection has a stable code.
    ///
    /// A wrapped storage or history rejection delegates to the taxonomy that
    /// owns it rather than acquiring a second name here, so one invariant keeps
    /// one code whichever layer refused it.
    #[test]
    fn every_history_facade_kind_has_a_stable_code() {
        use giwri_ritual::DocumentIdentity;

        let unidentifiable = DocumentIdentity::compute("not a document").unwrap_err();
        let storage = {
            let directory = tempfile::TempDir::new().unwrap();
            std::fs::write(
                directory.path().join(giwri_domain::ENGINE_STATE_DIRECTORY),
                b"x",
            )
            .unwrap();
            // The first substrate role a reopening touches is the metadata
            // file's content-index role, so that is whose refusal this
            // staged failure carries.
            giwri_lore::LoreStore::initialize(directory.path())
                .expect_err("a file where the engine-private root belongs is a storage failure")
                .kind()
                .clone()
        };
        let history = LoreErrorKind::History(giwri_history::HistoryError::new(
            "x",
            giwri_history::HistoryErrorKind::CrossGrimoireParent,
        ));

        let cases: &[(LoreErrorKind, &str)] = &[
            (LoreErrorKind::StoreNotInitialized, "store_not_initialized"),
            (
                LoreErrorKind::UnidentifiableDocument(unidentifiable),
                "unidentifiable_document",
            ),
            (
                LoreErrorKind::RitualNotTracked(String::new()),
                "ritual_not_tracked",
            ),
            (
                LoreErrorKind::NoDefaultBloodline(String::new()),
                "no_default_bloodline",
            ),
            (LoreErrorKind::BloodlineUnselected, "bloodline_unselected"),
            (
                LoreErrorKind::ExpectedScionMismatch {
                    expected: String::new(),
                    found: Vec::new(),
                },
                "expected_head_mismatch",
            ),
            (LoreErrorKind::IdenticalContent, "identical_content"),
            (
                LoreErrorKind::ContentIndexDefect(String::new()),
                "content_index_defect",
            ),
            (storage, "unwritable_record_registry"),
            (history, "cross_grimoire_parent"),
        ];
        for (kind, expected) in cases {
            assert_eq!((kind, lore_code(kind)), (kind, *expected));
        }

        let error = GiwriError::Lore(giwri_lore::LoreError::new(
            "x",
            LoreErrorKind::StoreNotInitialized,
        ));
        assert_eq!(code(&error), "store_not_initialized");
    }

    #[test]
    fn every_entry_selection_and_dataflow_exec_error_kind_has_a_stable_code() {
        use crate::exec_error::ExecError;

        let cases: &[(ExecErrorKind, &str)] = &[
            (
                ExecErrorKind::UndeclaredEntry(String::new()),
                "undeclared_entry",
            ),
            (
                ExecErrorKind::NoEntrySelected(Vec::new()),
                "no_entry_selected",
            ),
            (
                ExecErrorKind::InvalidEntryName(String::new()),
                "invalid_entry_name",
            ),
            (
                ExecErrorKind::UndecidableProducer(String::new()),
                "undecidable_producer",
            ),
            (
                ExecErrorKind::UnsupportedExecution(String::new()),
                "unsupported_execution",
            ),
            (
                ExecErrorKind::GraphUnorderable(String::new()),
                "graph_unorderable",
            ),
            (
                ExecErrorKind::UnsupportedEvidenceInput {
                    producer: String::new(),
                    consumer: String::new(),
                },
                "unsupported_evidence_input",
            ),
            (
                ExecErrorKind::UnsupportedCollectionInput {
                    producer: String::new(),
                    slot: String::new(),
                },
                "unsupported_collection_input",
            ),
            (
                ExecErrorKind::UnavailableSourceValue {
                    producer: String::new(),
                    slot: String::new(),
                    instead: String::new(),
                },
                "unavailable_source_value",
            ),
            (
                ExecErrorKind::GraphInstanceAdmission(String::new()),
                "graph_instance_admission",
            ),
            (
                ExecErrorKind::ExecutionProvenance(String::new()),
                "execution_provenance_failed",
            ),
            (
                ExecErrorKind::RitualRevisionAssociation(String::new()),
                "ritual_revision_association_failed",
            ),
            (
                ExecErrorKind::RitualRevisionAssociationChoiceRequired(String::new()),
                "ritual_revision_association_choice_required",
            ),
            (
                ExecErrorKind::RitualRevisionAssociationCancelled,
                "ritual_revision_association_cancelled",
            ),
            (
                ExecErrorKind::InputResolution(String::new()),
                "input_resolution_failed",
            ),
            (
                ExecErrorKind::InputConflicted(String::new()),
                "input_conflicted",
            ),
            (
                ExecErrorKind::BoundaryTerminal(String::new()),
                "boundary_terminal_unrecorded",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Exec(ExecError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    #[test]
    fn every_execution_capture_and_publish_infrastructure_exec_error_kind_has_a_stable_code() {
        let cases: &[(ExecErrorKind, &str)] = &[
            (
                ExecErrorKind::ExecutionStaging(String::new()),
                "execution_staging_failed",
            ),
            (
                ExecErrorKind::ExecutionRuntimeUnavailable(String::new()),
                "execution_runtime_unavailable",
            ),
            (
                ExecErrorKind::ExecutionReuseLookup(String::new()),
                "execution_reuse_lookup_failed",
            ),
            (
                ExecErrorKind::ExecutionAuthorization(String::new()),
                "execution_authorization_failed",
            ),
            (
                ExecErrorKind::ExecutionSubstitution(String::new()),
                "execution_substitution_failed",
            ),
            (
                ExecErrorKind::ExecutionUnobserved(String::new()),
                "execution_unobserved",
            ),
            (
                ExecErrorKind::EventStream(String::new()),
                "event_stream_unwritable",
            ),
            (
                ExecErrorKind::SandboxUnavailable(String::new()),
                "sandbox_unavailable",
            ),
            (
                ExecErrorKind::SandboxHelperUnauthenticated(String::new()),
                "sandbox_helper_unauthenticated",
            ),
            (
                ExecErrorKind::SandboxHelperUnconfined {
                    origin: String::new(),
                    path: String::new(),
                    diagnosis: String::new(),
                },
                "sandbox_helper_unconfined",
            ),
        ];
        assert_exec_codes(cases);
    }

    /// The boundary crossings' own infrastructure rejections.
    #[test]
    fn every_capture_and_publish_infrastructure_exec_error_kind_has_a_stable_code() {
        let cases: &[(ExecErrorKind, &str)] = &[
            (
                ExecErrorKind::CaptureRefinement(String::new()),
                "capture_refinement_refused",
            ),
            (
                ExecErrorKind::CaptureObservation(String::new()),
                "capture_observation_failed",
            ),
            (
                ExecErrorKind::CaptureEncoding(String::new()),
                "capture_encoding_failed",
            ),
            (
                ExecErrorKind::CaptureStorage(String::new()),
                "capture_storage_failed",
            ),
            (
                ExecErrorKind::CaptureUnmappedRefused(String::new()),
                "capture_unmapped_refused",
            ),
            (
                ExecErrorKind::PublishSource(String::new()),
                "publish_source_failed",
            ),
            (
                ExecErrorKind::PublishDestination(String::new()),
                "publish_destination_failed",
            ),
            (
                ExecErrorKind::PublishEncoding(String::new()),
                "publish_encoding_failed",
            ),
            (
                ExecErrorKind::PublishStorage(String::new()),
                "publish_storage_failed",
            ),
            (
                ExecErrorKind::PublishUnrecorded(String::new()),
                "publish_unrecorded_effect",
            ),
            (
                ExecErrorKind::PublishModeUsage(String::new()),
                "publish_mode_usage",
            ),
            (
                ExecErrorKind::UnpublishableContentKind(String::new()),
                "unpublishable_content_kind",
            ),
            (
                ExecErrorKind::MalformedContentRef {
                    operand: "<content-ref>",
                    message: String::new(),
                },
                "malformed_content_ref",
            ),
            (
                ExecErrorKind::Storage(String::new()),
                "unwritable_engine_substrate",
            ),
        ];
        assert_exec_codes(cases);
    }

    /// One stable code per kind, asserted the same way wherever the kinds are
    /// grouped.
    fn assert_exec_codes(cases: &[(ExecErrorKind, &str)]) {
        use crate::exec_error::ExecError;

        for (kind, expected) in cases {
            let error = GiwriError::Exec(ExecError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    /// The `why` family's recorded-history rejections: an identity that names
    /// nothing, names a fact of the wrong family, or names one whose history
    /// cannot be read at all.
    #[test]
    fn every_recorded_history_question_exec_error_kind_has_a_stable_code() {
        use crate::exec_error::ExecError;

        let cases: &[(ExecErrorKind, &str)] = &[
            (
                ExecErrorKind::MalformedObservationId {
                    expected: "Waking",
                    value: String::new(),
                },
                "malformed_observation_id",
            ),
            (
                ExecErrorKind::UnknownWaking(String::new()),
                "unknown_waking",
            ),
            (
                ExecErrorKind::UnknownActivation(String::new()),
                "unknown_activation",
            ),
            (
                ExecErrorKind::MalformedRuntimeResolutionId {
                    value: String::new(),
                    detail: String::new(),
                },
                "malformed_runtime_resolution_id",
            ),
            (
                ExecErrorKind::UnknownRuntimeResolution(String::new()),
                "unknown_runtime_resolution",
            ),
            (
                ExecErrorKind::MalformedGraphInstanceId {
                    value: String::new(),
                    detail: String::new(),
                },
                "malformed_graph_instance_id",
            ),
            (
                ExecErrorKind::UnknownGraphInstance(String::new()),
                "unknown_graph_instance",
            ),
            (
                ExecErrorKind::MalformedSecretSelection(String::new()),
                "malformed_secret_selection",
            ),
            (
                ExecErrorKind::InvocationArgument(String::new()),
                "invocation_argument_refused",
            ),
            (
                ExecErrorKind::RecordKindMismatch {
                    value: String::new(),
                    asked: "Activation",
                    found: "Waking",
                },
                "record_kind_mismatch",
            ),
            (
                ExecErrorKind::ActivationNotConflicted {
                    activation: String::new(),
                    state: "resolved",
                },
                "activation_not_conflicted",
            ),
            (
                ExecErrorKind::ActivationNotBoundary {
                    activation: String::new(),
                    state: "resolved",
                },
                "activation_not_boundary",
            ),
            (
                ExecErrorKind::UnreadableRecordedHistory(String::new()),
                "unreadable_recorded_history",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Exec(ExecError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    #[test]
    fn every_capture_warning_kind_has_a_stable_code() {
        let pattern = giwri_grammar::CapturePattern::new("src/").unwrap();
        let cases: &[(CaptureWarningKind, &str)] = &[
            (
                CaptureWarningKind::ExcludeRefinesEmptyCapture(pattern.clone()),
                "exclude_refines_empty_capture",
            ),
            (
                CaptureWarningKind::ExcludeCoveredByExclude {
                    exclude: pattern.clone(),
                    covered_by: pattern.clone(),
                },
                "exclude_covered_by_exclude",
            ),
            (
                CaptureWarningKind::IncludeEntirelyExcluded {
                    include: pattern.clone(),
                    exclude: pattern,
                },
                "include_entirely_excluded",
            ),
        ];
        for (kind, expected) in cases {
            assert_eq!((kind, warning_code(kind)), (kind, *expected));
        }
    }

    #[test]
    fn a_schema_without_a_topology_and_every_topology_report_have_stable_codes() {
        let refusal: GiwriError =
            CliError::new("giwri_schema", CliErrorKind::SchemaHasNoTopology).into();
        assert_eq!(code(&refusal), "schema_has_no_topology");
        let reports = [
            (TopologyReport::CohortCoverageGap, "cohort_coverage_gap"),
            (
                TopologyReport::CohortCoverageUnexamined,
                "cohort_coverage_unexamined",
            ),
            (
                TopologyReport::CohortUncountedResult,
                "cohort_uncounted_result",
            ),
            (
                TopologyReport::CohortVacuousOutcome,
                "cohort_vacuous_outcome",
            ),
            (
                TopologyReport::ContinuationOnlyOnFinalVisit,
                "continuation_only_on_final_visit",
            ),
            (TopologyReport::SideBranchPerVisit, "side_branch_per_visit"),
            (
                TopologyReport::TimingDependentInput,
                "timing_dependent_input",
            ),
            (TopologyReport::UnhandledExhaustion, "unhandled_exhaustion"),
            (TopologyReport::UnhandledFailure, "unhandled_failure"),
            (TopologyReport::UnhandledOutcome, "unhandled_outcome"),
        ];
        for (report, expected) in reports {
            assert_eq!(topology_report_code(report), expected);
        }
    }
}
