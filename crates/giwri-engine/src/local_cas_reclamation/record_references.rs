//! Closed, typed extraction of payload references from admitted record bodies.

use super::LocalCasReclamationError;
use crate::history_payload_refs;
use crate::record_encoding::RecordDecodeError;
use crate::{
    ActivationResolution, BoundaryFailure, CaptureRecord, EdgeObligationRecord,
    ExecutionContinuationRecord, GraphInstanceRecord, GraphInstanceSource, ImmutableValue,
    InputConflictFact, InvocationValuesRecord, JoinDecisionRecord, PublishAttempt,
    ResolvedInputSet, RouteDecisionRecord, RuntimeResolution, RuntimeResolutionResult,
    StdioFragment, TerminalDisposition, TerminalOccurrenceRecord, Waking, WakingResult,
};
use giwri_domain::{ContentDigest, DigestDomain, RecordId, RecordKind};
use giwri_history::HistoryRecord;
use giwri_store::{ContentStore, LocalObjectStore, RegisteredRecord};

#[cfg(test)]
#[path = "record_reference_tests.rs"]
mod tests;

fn input_value_references(value: ImmutableValue) -> impl Iterator<Item = ContentDigest> {
    let projected = value.content();
    let semantic = value.semantic_content();
    std::iter::once(projected).chain((semantic != projected).then_some(semantic))
}

/// Loads, validates, and decodes one admitted record body using the codec that
/// owns its record family, then returns only typed references to stored CAS
/// payloads. Identity digests are intentionally absent.
pub(super) fn decode_record_references(
    content: &ContentStore<LocalObjectStore>,
    record: RegisteredRecord,
) -> Result<Vec<ContentDigest>, LocalCasReclamationError> {
    let expected_domain = body_domain(record.kind())?;
    if record.digest().domain() != expected_domain {
        return Err(LocalCasReclamationError::BodyDomainMismatch {
            record: record.id(),
            expected: expected_domain,
            actual: record.digest().domain(),
        });
    }
    let bytes = content.load(&record.digest())?;
    let (body_id, references) = decode_typed_body(record.id(), record.kind(), &bytes)?;
    if body_id != record.id() {
        return Err(LocalCasReclamationError::BodyIdentityMismatch {
            admission: record.id(),
            body: body_id,
        });
    }
    Ok(references)
}

fn body_domain(kind: RecordKind) -> Result<DigestDomain, LocalCasReclamationError> {
    Ok(match kind {
        RecordKind::Grimoire => DigestDomain::HistoryGrimoire,
        RecordKind::RitualRevision => DigestDomain::HistoryRitualRevision,
        RecordKind::TetherResolution => DigestDomain::HistoryTetherResolution,
        RecordKind::Bloodline => DigestDomain::HistoryBloodline,
        RecordKind::BloodlineAdvance => DigestDomain::HistoryBloodlineAdvance,
        RecordKind::GrimoireDerivation => DigestDomain::HistoryGrimoireDerivation,
        RecordKind::GraphInstance => GraphInstanceRecord::DOMAIN,
        RecordKind::InvocationValues => InvocationValuesRecord::DOMAIN,
        RecordKind::LoopVisit => crate::LoopVisitRecord::DOMAIN,
        RecordKind::RouteDecision => RouteDecisionRecord::DOMAIN,
        RecordKind::EdgeObligation => EdgeObligationRecord::DOMAIN,
        RecordKind::JoinDecision => JoinDecisionRecord::DOMAIN,
        RecordKind::TerminalOccurrence => TerminalOccurrenceRecord::DOMAIN,
        RecordKind::ExecutionContinuation => ExecutionContinuationRecord::DOMAIN,
        RecordKind::Activation => crate::ActivationRecord::DOMAIN,
        RecordKind::ResolvedInputSet => ResolvedInputSet::DOMAIN,
        RecordKind::InputConflict => InputConflictFact::DOMAIN,
        RecordKind::RuntimeResolution => RuntimeResolution::DOMAIN,
        RecordKind::RuntimeResolutionResult => RuntimeResolutionResult::DOMAIN,
        RecordKind::ExpansionInstance
        | RecordKind::MappedOccurrence
        | RecordKind::Promotion
        | RecordKind::Interment
        | RecordKind::Resurrection => {
            return Err(LocalCasReclamationError::UnsupportedRecordFamily(kind));
        }
        RecordKind::Waking => Waking::DOMAIN,
        RecordKind::WakingResult => WakingResult::DOMAIN,
        RecordKind::ActivationResolution => ActivationResolution::DOMAIN,
        RecordKind::TerminalDisposition => TerminalDisposition::DOMAIN,
        RecordKind::Capture => CaptureRecord::DOMAIN,
        RecordKind::PublishAttempt => PublishAttempt::DOMAIN,
        RecordKind::BoundaryFailure => BoundaryFailure::DOMAIN,
        RecordKind::StdioFragment => StdioFragment::DOMAIN,
        RecordKind::ReuseDecision => crate::ReuseDecision::DOMAIN,
        RecordKind::AdmissionDecision => crate::AdmissionRecord::DOMAIN,
        RecordKind::Exhaustion => crate::ExhaustionRecord::DOMAIN,
        RecordKind::GroupStop => crate::GroupStopRecord::DOMAIN,
        RecordKind::GroupResult => crate::GroupResultRecord::DOMAIN,
        RecordKind::MemberClaim => crate::MemberClaimRecord::DOMAIN,
    })
}

fn decode_typed_body(
    admitted_id: RecordId,
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    match kind {
        RecordKind::Grimoire
        | RecordKind::RitualRevision
        | RecordKind::TetherResolution
        | RecordKind::Bloodline
        | RecordKind::BloodlineAdvance
        | RecordKind::GrimoireDerivation => decode_history(admitted_id, kind, bytes),
        RecordKind::GraphInstance
        | RecordKind::InvocationValues
        | RecordKind::ExecutionContinuation
        | RecordKind::LoopVisit
        | RecordKind::RouteDecision
        | RecordKind::EdgeObligation
        | RecordKind::JoinDecision
        | RecordKind::Activation => decode_provenance(kind, bytes),
        RecordKind::TerminalOccurrence => decode_terminal_occurrence(kind, bytes),
        RecordKind::ResolvedInputSet | RecordKind::InputConflict => decode_inputs(kind, bytes),
        RecordKind::RuntimeResolution
        | RecordKind::RuntimeResolutionResult
        | RecordKind::Waking
        | RecordKind::WakingResult
        | RecordKind::ActivationResolution => decode_execution(kind, bytes),
        RecordKind::TerminalDisposition
        | RecordKind::Capture
        | RecordKind::PublishAttempt
        | RecordKind::BoundaryFailure
        | RecordKind::StdioFragment
        | RecordKind::ReuseDecision => decode_boundary(kind, bytes),
        RecordKind::GroupResult | RecordKind::MemberClaim => decode_group(kind, bytes),
        RecordKind::AdmissionDecision | RecordKind::Exhaustion | RecordKind::GroupStop => {
            decode_consumer_control(kind, bytes)
        }
        RecordKind::ExpansionInstance
        | RecordKind::MappedOccurrence
        | RecordKind::Promotion
        | RecordKind::Interment
        | RecordKind::Resurrection => Err(LocalCasReclamationError::UnsupportedRecordFamily(kind)),
    }
}

/// A 0.6 admission decision, loop exhaustion, or fail-fast group stop.
/// Each body names only other records, never a payload, so it keeps no
/// object reachable by itself; decoding it still proves the body is the
/// family's canonical form and names the admitted identity.
fn decode_consumer_control(
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    let id = match kind {
        RecordKind::AdmissionDecision => {
            crate::AdmissionRecord::decode(bytes).map(|body| body.id())
        }
        RecordKind::Exhaustion => crate::ExhaustionRecord::decode(bytes).map(|body| body.id()),
        RecordKind::GroupStop => crate::GroupStopRecord::decode(bytes).map(|body| body.id()),
        _ => return Err(LocalCasReclamationError::UnsupportedRecordFamily(kind)),
    }
    .map_err(|error| decode_error(kind, &error))?;
    Ok((id, Vec::new()))
}

/// A fail-fast group's result and member claims (plan §4.8). A result
/// names records, not payloads; a settlement claim's binding names every
/// object its member's staging published into the CAS.
fn decode_group(
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    let malformed = |error: RecordDecodeError| decode_error(kind, &error);
    if kind == RecordKind::GroupResult {
        return crate::GroupResultRecord::decode(bytes)
            .map(|body| (body.id(), Vec::new()))
            .map_err(malformed);
    }
    crate::MemberClaimRecord::decode(bytes)
        .map(|body| {
            let staged = body
                .settlement_binding()
                .map(|binding| binding.staged().to_vec())
                .unwrap_or_default();
            (body.id(), staged)
        })
        .map_err(malformed)
}

fn decode_history(
    admitted_id: RecordId,
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    let record = HistoryRecord::decode(admitted_id, bytes).map_err(|error| {
        LocalCasReclamationError::MalformedRecordBody {
            kind,
            detail: error.to_string(),
        }
    })?;
    let references = history_payload_refs::direct_content_references(&record);
    Ok((record.id(), references))
}

fn decode_provenance(
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    match kind {
        RecordKind::GraphInstance => {
            let body =
                GraphInstanceRecord::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            let mut references = vec![
                body.definition_text(),
                body.effective_configuration(),
                body.admission_tree(),
            ];
            if let GraphInstanceSource::ProjectRelative {
                captured_value: Some(value),
                ..
            } = body.source()
            {
                references.push(*value);
            }
            Ok((body.id(), references))
        }
        RecordKind::InvocationValues => {
            let body = InvocationValuesRecord::decode(bytes)
                .map_err(|error| decode_error(kind, &error))?;
            let references = std::iter::once(body.effective_configuration())
                .chain(
                    body.arguments()
                        .iter()
                        .map(crate::EffectiveArgumentReference::value),
                )
                .collect();
            Ok((body.id(), references))
        }
        RecordKind::LoopVisit => {
            let body = crate::LoopVisitRecord::decode(bytes)
                .map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), body.content_references().collect()))
        }
        RecordKind::RouteDecision => {
            let body =
                RouteDecisionRecord::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), body.content_references().collect()))
        }
        RecordKind::EdgeObligation => {
            let body =
                EdgeObligationRecord::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), body.content_references().collect()))
        }
        RecordKind::JoinDecision => {
            let body =
                JoinDecisionRecord::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), body.content_references().collect()))
        }
        RecordKind::ExecutionContinuation => {
            let body = ExecutionContinuationRecord::decode(bytes)
                .map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        RecordKind::Activation => {
            let body = crate::ActivationRecord::decode(bytes)
                .map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        _ => Err(LocalCasReclamationError::UnsupportedRecordFamily(kind)),
    }
}

fn decode_inputs(
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    match kind {
        RecordKind::ResolvedInputSet => {
            let body =
                ResolvedInputSet::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            let references = body
                .inputs()
                .iter()
                .flat_map(|input| input_value_references(input.value()))
                .chain(
                    body.stdin()
                        .into_iter()
                        .flat_map(|stdin| input_value_references(stdin.value())),
                )
                .collect();
            Ok((body.id(), references))
        }
        RecordKind::InputConflict => {
            let body =
                InputConflictFact::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            let references = body
                .witness()
                .overlaps()
                .iter()
                .flat_map(|overlap| {
                    [overlap.first().value(), overlap.second().value()]
                        .into_iter()
                        .chain(overlap.overlap().held())
                        .chain(std::iter::once(overlap.overlap().asserted()))
                        .flat_map(input_value_references)
                })
                .collect();
            Ok((body.id(), references))
        }
        _ => Err(LocalCasReclamationError::UnsupportedRecordFamily(kind)),
    }
}

fn decode_terminal_occurrence(
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    let body =
        TerminalOccurrenceRecord::decode(bytes).map_err(|error| decode_error(kind, &error))?;
    Ok((body.id(), body.content_references().collect()))
}

fn decode_execution(
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    match kind {
        RecordKind::RuntimeResolution => {
            let body =
                RuntimeResolution::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        RecordKind::RuntimeResolutionResult => {
            let body = RuntimeResolutionResult::decode(bytes)
                .map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        RecordKind::Waking => {
            let body = Waking::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        RecordKind::WakingResult => WakingResult::content_references_from_body(bytes)
            .map_err(|error| decode_error(kind, &error)),
        RecordKind::ActivationResolution => {
            ActivationResolution::content_references_from_body(bytes)
                .map_err(|error| decode_error(kind, &error))
        }
        _ => Err(LocalCasReclamationError::UnsupportedRecordFamily(kind)),
    }
}

fn decode_boundary(
    kind: RecordKind,
    bytes: &[u8],
) -> Result<(RecordId, Vec<ContentDigest>), LocalCasReclamationError> {
    match kind {
        RecordKind::TerminalDisposition => {
            let body =
                TerminalDisposition::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        RecordKind::Capture => {
            let body = CaptureRecord::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), vec![body.tree()]))
        }
        RecordKind::PublishAttempt => {
            let body = PublishAttempt::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            let references = [
                Some(body.source()),
                body.preserved_pre_state(),
                body.merged_result(),
            ]
            .into_iter()
            .flatten()
            .collect();
            Ok((body.id(), references))
        }
        RecordKind::BoundaryFailure => {
            let body =
                BoundaryFailure::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        RecordKind::StdioFragment => {
            let body = StdioFragment::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            let references = [
                body.stdio().stdout().head(),
                body.stdio().stdout().tail(),
                body.stdio().stderr().head(),
                body.stdio().stderr().tail(),
            ]
            .into_iter()
            .flatten()
            .collect();
            Ok((body.id(), references))
        }
        RecordKind::ReuseDecision => {
            let body =
                crate::ReuseDecision::decode(bytes).map_err(|error| decode_error(kind, &error))?;
            Ok((body.id(), Vec::new()))
        }
        _ => Err(LocalCasReclamationError::UnsupportedRecordFamily(kind)),
    }
}

fn decode_error(kind: RecordKind, error: &RecordDecodeError) -> LocalCasReclamationError {
    LocalCasReclamationError::MalformedRecordBody {
        kind,
        detail: error.to_string(),
    }
}
