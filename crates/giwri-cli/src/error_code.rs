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
use giwri_definition::{
    CanonicalJsonError, CaptureWarningKind, DefinitionErrorKind, GraphErrorKind,
    NormalizationErrorKind,
};
use giwri_lore::LoreErrorKind;

/// The stable machine code for one [`GiwriError`], whichever layer produced
/// it.
#[must_use]
pub fn code(error: &GiwriError) -> &'static str {
    match error {
        GiwriError::Definition(error) => definition_code(error.kind()),
        GiwriError::Graph(error) => graph_code(error.kind()),
        GiwriError::Normalization(error) => normalization_code(error.kind()),
        GiwriError::Cli(error) => cli_code(error.kind()),
        GiwriError::Lore(error) => lore_code(error.kind()),
    }
}

/// The stable machine code for one Capture narrowing warning.
#[must_use]
pub fn warning_code(kind: &CaptureWarningKind) -> &'static str {
    match kind {
        CaptureWarningKind::ExcludeRefinesEmptyCapture(_) => "exclude_refines_empty_capture",
        CaptureWarningKind::ExcludeRefinesNoInclude(_) => "exclude_refines_no_include",
        CaptureWarningKind::IncludeEntirelyExcluded { .. } => "include_entirely_excluded",
    }
}

fn definition_code(kind: &DefinitionErrorKind) -> &'static str {
    match kind {
        DefinitionErrorKind::Syntax(_) => "syntax",
        DefinitionErrorKind::MissingKey => "missing_key",
        DefinitionErrorKind::UnknownKey(_) => "unknown_key",
        DefinitionErrorKind::UnexpectedType { .. } => "unexpected_type",
        DefinitionErrorKind::MalformedSchemaVersion(_) => "malformed_schema_version",
        DefinitionErrorKind::UnsupportedSchemaVersion(_) => "unsupported_schema_version",
        DefinitionErrorKind::EmptyList => "empty_list",
        DefinitionErrorKind::InvalidName(_) => "invalid_name",
        DefinitionErrorKind::ReservedProducerName => "reserved_producer_name",
        DefinitionErrorKind::DuplicateProducerName => "duplicate_producer_name",
        DefinitionErrorKind::InvalidSlotReference(_) => "invalid_slot_reference",
        DefinitionErrorKind::InvalidViewPath(_) => "invalid_view_path",
        DefinitionErrorKind::InvalidCapturePattern(_) => "invalid_capture_pattern",
        DefinitionErrorKind::UnknownValue { .. } => "unknown_value",
        DefinitionErrorKind::ConflictingInputSource => "conflicting_input_source",
        DefinitionErrorKind::MissingInputSource => "missing_input_source",
        DefinitionErrorKind::MissingSlotPath => "missing_slot_path",
        DefinitionErrorKind::UnexpectedSlotPath => "unexpected_slot_path",
        DefinitionErrorKind::InvalidTimeout(_) => "invalid_timeout",
        DefinitionErrorKind::UndefinedGatherSlot(_) => "undefined_gather_slot",
        DefinitionErrorKind::UndefinedGatherSlotKind(_) => "undefined_gather_slot_kind",
        DefinitionErrorKind::MissingGatherPopulationSlot => "missing_gather_population_slot",
        DefinitionErrorKind::ProbabilityOutOfRange(_) => "probability_out_of_range",
        DefinitionErrorKind::UndeclaredFaultTarget(_) => "undeclared_fault_target",
        DefinitionErrorKind::DuplicateFaultTarget(_) => "duplicate_fault_target",
    }
}

fn graph_code(kind: &GraphErrorKind) -> &'static str {
    match kind {
        GraphErrorKind::DuplicateInputEntry { .. } => "duplicate_input_entry",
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
        CliErrorKind::PathOutsideProject => "path_outside_project",
        CliErrorKind::MalformedTrackedPath(_) => "malformed_tracked_path",
        CliErrorKind::MalformedRevisionId(_) => "malformed_revision_id",
        CliErrorKind::InvalidRitualName(_) => "invalid_ritual_name",
        CliErrorKind::InvalidProvenanceNote(_) => "invalid_provenance_note",
    }
}

/// The stable machine code for one [`LoreErrorKind`], whichever store
/// rejection produced it.
fn lore_code(kind: &LoreErrorKind) -> &'static str {
    match kind {
        LoreErrorKind::StoreNotInitialized => "store_not_initialized",
        LoreErrorKind::UnreadableStore(_) => "unreadable_store",
        LoreErrorKind::UnwritableStore(_) => "unwritable_store",
        LoreErrorKind::UnexpectedStoreEntry(_) => "unexpected_store_entry",
        LoreErrorKind::MalformedRecordBytes(_) => "malformed_record_bytes",
        LoreErrorKind::DuplicateRecordMember(_) => "duplicate_record_member",
        LoreErrorKind::UnknownRecordMember(_) => "unknown_record_member",
        LoreErrorKind::MissingRecordMember => "missing_record_member",
        LoreErrorKind::MisplacedRecordMember(_) => "misplaced_record_member",
        LoreErrorKind::UnexpectedMemberShape { .. } => "unexpected_member_shape",
        LoreErrorKind::UnsupportedRecordSchema(_) => "unsupported_record_schema",
        LoreErrorKind::UnknownVocabulary { .. } => "unknown_vocabulary",
        LoreErrorKind::MalformedObservationIdentity(_) => "malformed_observation_identity",
        LoreErrorKind::MalformedDigest(_) => "malformed_digest",
        LoreErrorKind::UnexpectedDigestDomain { .. } => "unexpected_digest_domain",
        LoreErrorKind::MalformedRitualName(_) => "malformed_ritual_name",
        LoreErrorKind::MalformedTrackedPath(_) => "malformed_tracked_path_record",
        LoreErrorKind::MalformedProvenanceNote(_) => "malformed_provenance_note",
        LoreErrorKind::StorageKeyMismatch { .. } => "storage_key_mismatch",
        LoreErrorKind::SnapshotDigestMismatch => "snapshot_digest_mismatch",
        LoreErrorKind::MissingSnapshotPayload => "missing_snapshot_payload",
        LoreErrorKind::ConflictingRevisionRecord => "conflicting_revision_record",
        LoreErrorKind::RecordedIdentityMismatch(_) => "recorded_identity_mismatch",
        LoreErrorKind::RitualAlreadyTracked(_) => "ritual_already_tracked",
        LoreErrorKind::RitualNotTracked(_) => "ritual_not_tracked",
        LoreErrorKind::ExpectedHeadMismatch { .. } => "expected_head_mismatch",
        LoreErrorKind::UnknownParentRevision(_) => "unknown_parent_revision",
        LoreErrorKind::MissingRevisionRecord(_) => "missing_revision_record",
        LoreErrorKind::RevisionParentCycle(_) => "revision_parent_cycle",
        LoreErrorKind::IdenticalContent => "identical_content",
        LoreErrorKind::UnidentifiableDocument(_) => "unidentifiable_document",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_error::CliError;
    use giwri_definition::{DefinitionError, GraphError, Name};

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    #[test]
    fn every_definition_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (DefinitionErrorKind::Syntax(String::new()), "syntax"),
            (DefinitionErrorKind::MissingKey, "missing_key"),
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
                    giwri_definition::SchemaVersionError::ComponentCount,
                ),
                "malformed_schema_version",
            ),
            (
                DefinitionErrorKind::UnsupportedSchemaVersion("0.0.2".to_owned()),
                "unsupported_schema_version",
            ),
            (DefinitionErrorKind::EmptyList, "empty_list"),
            (
                DefinitionErrorKind::InvalidName(giwri_definition::NameError::Empty),
                "invalid_name",
            ),
            (
                DefinitionErrorKind::ReservedProducerName,
                "reserved_producer_name",
            ),
            (
                DefinitionErrorKind::DuplicateProducerName,
                "duplicate_producer_name",
            ),
            (
                DefinitionErrorKind::InvalidSlotReference(
                    giwri_definition::SlotRefError::MissingSeparator,
                ),
                "invalid_slot_reference",
            ),
            (
                DefinitionErrorKind::InvalidViewPath(giwri_definition::ViewPathError::Relative),
                "invalid_view_path",
            ),
            (
                DefinitionErrorKind::InvalidCapturePattern(
                    giwri_definition::CapturePatternError::Empty,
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
                DefinitionErrorKind::ConflictingInputSource,
                "conflicting_input_source",
            ),
            (
                DefinitionErrorKind::MissingInputSource,
                "missing_input_source",
            ),
            (DefinitionErrorKind::MissingSlotPath, "missing_slot_path"),
            (
                DefinitionErrorKind::UnexpectedSlotPath,
                "unexpected_slot_path",
            ),
            (
                DefinitionErrorKind::InvalidTimeout(
                    giwri_definition::AuthoredDurationError::MissingUnit,
                ),
                "invalid_timeout",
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

    /// The V0.0.1 authored Gather surface's document-shape errors.
    #[test]
    fn every_gather_shape_error_kind_has_a_stable_code() {
        let cases: &[(DefinitionErrorKind, &str)] = &[
            (
                DefinitionErrorKind::UndefinedGatherSlot(name("a")),
                "undefined_gather_slot",
            ),
            (
                DefinitionErrorKind::UndefinedGatherSlotKind(giwri_definition::SlotKind::File),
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
        let reference = giwri_definition::SlotRef::parse("a.b").unwrap();
        let cases: &[(GraphErrorKind, &str)] = &[
            (
                GraphErrorKind::DuplicateInputEntry {
                    declared_at: String::new(),
                },
                "duplicate_input_entry",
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
                    kind: giwri_definition::SlotKind::File,
                },
                "collection_slot_is_not_a_collection",
            ),
            (
                GraphErrorKind::TemplateIsNotASummon(name("a")),
                "template_is_not_a_summon",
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
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Graph(GraphError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    #[test]
    fn every_graph_shape_error_kind_has_a_stable_code() {
        let reference = giwri_definition::SlotRef::parse("a.b").unwrap();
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
                    disposition: giwri_definition::Disposition::ContractFailed,
                },
                "resolution_input_unavailable",
            ),
            (
                GraphErrorKind::EvidenceInputUnavailable {
                    reference,
                    disposition: giwri_definition::Disposition::Resolved,
                },
                "evidence_input_unavailable",
            ),
            (
                GraphErrorKind::OverlappingInputTargets {
                    first: giwri_definition::ViewPath::new("/a").unwrap(),
                    second: giwri_definition::ViewPath::new("/b").unwrap(),
                },
                "overlapping_input_targets",
            ),
            (
                GraphErrorKind::ContradictoryScopes {
                    path: giwri_definition::ViewPath::new("/a").unwrap(),
                    declared_at: String::new(),
                },
                "contradictory_scopes",
            ),
            (
                GraphErrorKind::IncoherentRefinement {
                    broad: giwri_definition::BindingKind::Create,
                    broad_path: giwri_definition::ViewPath::new("/a").unwrap(),
                    narrow: giwri_definition::BindingKind::Edit,
                    narrow_path: giwri_definition::ViewPath::new("/a/b").unwrap(),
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
            "giwri_schema = \"0.1.0\"\n[ritual]\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n",
        );
        let rejected: GiwriError = giwri_definition::DocumentIdentity::compute(text)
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
            (CliErrorKind::PathOutsideProject, "path_outside_project"),
            (
                CliErrorKind::MalformedTrackedPath(giwri_core::LogicalPath::new("").unwrap_err()),
                "malformed_tracked_path",
            ),
            (
                CliErrorKind::MalformedRevisionId(
                    "not-a-uuid"
                        .parse::<giwri_core::DefinitionRevisionId>()
                        .unwrap_err(),
                ),
                "malformed_revision_id",
            ),
            (
                CliErrorKind::InvalidRitualName(giwri_definition::Name::new("").unwrap_err()),
                "invalid_ritual_name",
            ),
            (
                CliErrorKind::InvalidProvenanceNote(
                    giwri_lore::ProvenanceNote::new("").unwrap_err(),
                ),
                "invalid_provenance_note",
            ),
        ];
        for (kind, expected) in cases {
            let error = GiwriError::Cli(CliError::new("x", kind.clone()));
            assert_eq!((kind, code(&error)), (kind, *expected));
        }
    }

    #[test]
    fn every_layout_and_record_lore_kind_has_a_stable_code() {
        let cases: &[(LoreErrorKind, &str)] = &[
            (LoreErrorKind::StoreNotInitialized, "store_not_initialized"),
            (
                LoreErrorKind::UnreadableStore(String::new()),
                "unreadable_store",
            ),
            (
                LoreErrorKind::UnwritableStore(String::new()),
                "unwritable_store",
            ),
            (
                LoreErrorKind::UnexpectedStoreEntry(String::new()),
                "unexpected_store_entry",
            ),
            (
                LoreErrorKind::MalformedRecordBytes(String::new()),
                "malformed_record_bytes",
            ),
            (
                LoreErrorKind::DuplicateRecordMember(String::new()),
                "duplicate_record_member",
            ),
            (
                LoreErrorKind::UnknownRecordMember(String::new()),
                "unknown_record_member",
            ),
            (LoreErrorKind::MissingRecordMember, "missing_record_member"),
            (
                LoreErrorKind::MisplacedRecordMember(String::new()),
                "misplaced_record_member",
            ),
            (
                LoreErrorKind::UnexpectedMemberShape {
                    expected: "a string",
                    found: "an array",
                },
                "unexpected_member_shape",
            ),
            (
                LoreErrorKind::UnsupportedRecordSchema(String::new()),
                "unsupported_record_schema",
            ),
            (
                LoreErrorKind::UnknownVocabulary {
                    value: String::new(),
                    expected: "'bound' or 'unbound'",
                },
                "unknown_vocabulary",
            ),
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
    fn every_content_and_operation_lore_kind_has_a_stable_code() {
        use giwri_core::{ContentDigest, DefinitionRevisionId, DigestDomain};
        use giwri_definition::DocumentIdentity;
        use std::str::FromStr as _;

        let revision = DefinitionRevisionId::generate();
        let malformed_identity = DefinitionRevisionId::from_str("not-a-uuid").unwrap_err();
        let malformed_digest = ContentDigest::from_str("not-a-digest").unwrap_err();
        let malformed_name = giwri_definition::Name::new("").unwrap_err();
        let malformed_path = giwri_core::LogicalPath::new("/absolute").unwrap_err();
        let malformed_note = giwri_lore::ProvenanceNote::new("").unwrap_err();
        let unidentifiable = DocumentIdentity::compute("not a document").unwrap_err();

        let cases: &[(LoreErrorKind, &str)] = &[
            (
                LoreErrorKind::MalformedObservationIdentity(malformed_identity),
                "malformed_observation_identity",
            ),
            (
                LoreErrorKind::MalformedDigest(malformed_digest),
                "malformed_digest",
            ),
            (
                LoreErrorKind::UnexpectedDigestDomain {
                    expected: DigestDomain::DefinitionText,
                    found: DigestDomain::NormalizedDefinition,
                },
                "unexpected_digest_domain",
            ),
            (
                LoreErrorKind::MalformedRitualName(malformed_name),
                "malformed_ritual_name",
            ),
            (
                LoreErrorKind::MalformedTrackedPath(malformed_path),
                "malformed_tracked_path_record",
            ),
            (
                LoreErrorKind::MalformedProvenanceNote(malformed_note),
                "malformed_provenance_note",
            ),
            (
                LoreErrorKind::StorageKeyMismatch {
                    expected: String::new(),
                    found: String::new(),
                },
                "storage_key_mismatch",
            ),
            (
                LoreErrorKind::SnapshotDigestMismatch,
                "snapshot_digest_mismatch",
            ),
            (
                LoreErrorKind::MissingSnapshotPayload,
                "missing_snapshot_payload",
            ),
            (
                LoreErrorKind::ConflictingRevisionRecord,
                "conflicting_revision_record",
            ),
            (
                LoreErrorKind::RecordedIdentityMismatch(String::new()),
                "recorded_identity_mismatch",
            ),
            (
                LoreErrorKind::RitualAlreadyTracked(String::new()),
                "ritual_already_tracked",
            ),
            (
                LoreErrorKind::RitualNotTracked(String::new()),
                "ritual_not_tracked",
            ),
            (
                LoreErrorKind::ExpectedHeadMismatch {
                    expected: revision,
                    found: revision,
                },
                "expected_head_mismatch",
            ),
            (
                LoreErrorKind::UnknownParentRevision(revision),
                "unknown_parent_revision",
            ),
            (
                LoreErrorKind::MissingRevisionRecord(revision),
                "missing_revision_record",
            ),
            (
                LoreErrorKind::RevisionParentCycle(revision),
                "revision_parent_cycle",
            ),
            (LoreErrorKind::IdenticalContent, "identical_content"),
            (
                LoreErrorKind::UnidentifiableDocument(unidentifiable),
                "unidentifiable_document",
            ),
        ];
        for (kind, expected) in cases {
            assert_eq!((kind, lore_code(kind)), (kind, *expected));
        }
    }

    #[test]
    fn every_capture_warning_kind_has_a_stable_code() {
        let pattern = giwri_definition::CapturePattern::new("src/").unwrap();
        let cases: &[(CaptureWarningKind, &str)] = &[
            (
                CaptureWarningKind::ExcludeRefinesEmptyCapture(pattern.clone()),
                "exclude_refines_empty_capture",
            ),
            (
                CaptureWarningKind::ExcludeRefinesNoInclude(pattern.clone()),
                "exclude_refines_no_include",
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
}
