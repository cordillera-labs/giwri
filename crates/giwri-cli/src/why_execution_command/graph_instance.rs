//! The recorded `GraphInstance` projection and its operator-facing rendering.

use super::{
    ExecError, ExecErrorKind, GiwriError, Recorded, RecordedQuestion, WhyActivationProvenance,
    activation_provenance, corrupt_provenance, mismatched, unreadable,
};
use giwri_domain::{ContentDigest, InvocationCause, RecordId, RecordKind, clock_quality_keyword};
use giwri_engine::{
    CaptureRecord, ExecutionContinuationRecord, GraphInstanceRecord, GraphInstanceSource,
};
use giwri_history::{HistoryIdentity, RitualRevisionId};
use giwri_store::Promised;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One exact source or effective-configuration value pinned by a run root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyPinnedContent {
    pub identity: String,
    /// Exact decoded UTF-8 content, not re-read or reconstructed from a file.
    pub content: String,
}

/// The source locator and the independent relation to the admission Capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceSource {
    /// `project_relative` or `external_local_path`.
    pub kind: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matches_loaded_text: Option<bool>,
}

/// The answer to `why graph-instance <graph-instance-id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstance {
    pub graph_instance: String,
    pub continuation: String,
    pub started_at_utc_ms: i64,
    pub clock_quality: String,
    pub executor_profile: String,
    pub giwri_version: String,
    pub project: String,
    pub admission_capture: String,
    pub admission_tree: String,
    pub definition_text: WhyPinnedContent,
    pub normalized_ritual: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_fault_overlay: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_run_metadata: Option<String>,
    pub elaborated_graph: String,
    pub effective_configuration: WhyPinnedContent,
    pub source: WhyGraphInstanceSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ritual_revision: Option<String>,
    /// The complete verified continuation tree for this `GraphInstance`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub continuations: Vec<WhyGraphInstanceContinuation>,
    /// One independently projected result for each selected leaf. Sibling
    /// Activations are never combined into one synthetic branch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<WhyGraphInstanceBranch>,
    /// Compatibility projection for root-only histories. When the run has
    /// descendants, use `branches` because the Activation state is branch-local.
    pub activations: Vec<WhyGraphInstanceActivation>,
}

/// One node in a `GraphInstance`'s recorded continuation tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceContinuation {
    pub continuation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The exact direct-segment cut this continuation froze from its parent.
    /// The root has no cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frontier: Option<Vec<String>>,
}

/// The composed state of one explicitly selected leaf continuation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceBranch {
    pub leaf: String,
    pub lineage: Vec<String>,
    pub segments: Vec<WhyContinuationSegment>,
    pub activations: Vec<WhyGraphInstanceActivation>,
}

/// The direct execution facts attributed to one continuation in a branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyContinuationSegment {
    pub continuation: String,
    pub records: Vec<String>,
    pub activations: Vec<String>,
    pub wakings: Vec<String>,
}

/// One recorded visit in a branch-specific `GraphInstance` projection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGraphInstanceActivation {
    pub continuation: String,
    pub activation: String,
    pub summon: String,
    pub state: String,
    pub provenance: WhyActivationProvenance,
}

/// Resolve the immutable root and all the Activations it owns using retained
/// history and CAS only. The current Ritual path is never consulted.
pub fn explain_graph_instance(
    recorded: &Recorded,
    value: &str,
) -> Result<WhyGraphInstance, GiwriError> {
    let location = RecordedQuestion::GraphInstance.location();
    let (id, instance) = resolve_graph_instance(recorded, value, location)?;
    validate_revision_association(recorded, instance, location)?;
    let (continuation, capture) = graph_instance_links(recorded, id, instance, location)?;
    let (definition_text, configuration_text) = pinned_instance_text(recorded, instance, location)?;
    let branch_recoveries = giwri_engine::reconstruct_branches_from_snapshot(
        recorded.content.as_ref(),
        &recorded.snapshot,
        id,
        &Promised::nothing(),
    )
    .map_err(|error| unreadable(location, &error))?;
    let branches = branch_recoveries
        .iter()
        .map(|branch| graph_instance_branch(recorded, branch))
        .collect::<Result<Vec<_>, _>>()?;
    let mut depth_by_continuation = BTreeMap::new();
    for branch in &branches {
        for (depth, continuation) in branch.lineage.iter().enumerate() {
            depth_by_continuation
                .entry(continuation.clone())
                .or_insert(depth);
        }
    }
    let mut continuations: Vec<_> = recorded
        .continuations
        .iter()
        .filter(|record| record.graph_instance() == id)
        .map(|record| WhyGraphInstanceContinuation {
            continuation: record.id().to_string(),
            parent: record.parent().map(|parent| parent.to_string()),
            frontier: record
                .frontier()
                .map(|records| records.iter().map(ToString::to_string).collect()),
        })
        .collect();
    continuations.sort_by(|left, right| {
        depth_by_continuation
            .get(&left.continuation)
            .cmp(&depth_by_continuation.get(&right.continuation))
            .then_with(|| left.continuation.cmp(&right.continuation))
    });
    // Preserve the existing compact field for an unbranched, root-only run.
    // Once a child exists, an Activation's lifecycle is a property of a
    // selected branch, so the branch-scoped projections are the only truthful
    // place to render it.
    let activations = if branches.len() == 1 && branches[0].lineage.len() == 1 {
        branches[0].activations.clone()
    } else {
        Vec::new()
    };
    let started_at = instance.started_at();
    Ok(WhyGraphInstance {
        graph_instance: id.to_string(),
        continuation: continuation.id().to_string(),
        started_at_utc_ms: started_at.utc_ms(),
        clock_quality: clock_quality_keyword(started_at.clock()).to_owned(),
        executor_profile: instance.executor_profile().to_owned(),
        giwri_version: instance.giwri_version().to_owned(),
        project: capture.authority().project().to_string(),
        admission_capture: capture.id().to_string(),
        admission_tree: capture.tree().to_string(),
        definition_text: WhyPinnedContent {
            identity: instance.definition_text().to_string(),
            content: definition_text,
        },
        normalized_ritual: instance.normalized_ritual().to_string(),
        normalized_fault_overlay: digest_spelling(instance.normalized_fault_overlay()),
        normalized_run_metadata: digest_spelling(instance.normalized_run_metadata()),
        elaborated_graph: instance.elaborated_graph().to_string(),
        effective_configuration: WhyPinnedContent {
            identity: instance.effective_configuration().to_string(),
            content: configuration_text,
        },
        source: why_graph_instance_source(instance.source()),
        ritual_revision: instance
            .ritual_revision()
            .map(|revision| revision.to_string()),
        continuations,
        branches,
        activations,
    })
}

#[expect(
    clippy::manual_map,
    reason = "the explicit Some/None match keeps both persisted optional digest shapes in coverage"
)]
pub(super) fn digest_spelling(digest: Option<ContentDigest>) -> Option<String> {
    match digest {
        Some(digest) => Some(digest.to_string()),
        None => None,
    }
}

fn resolve_graph_instance<'a>(
    recorded: &'a Recorded,
    value: &str,
    location: &str,
) -> Result<(RecordId, &'a GraphInstanceRecord), GiwriError> {
    let id = value.parse::<RecordId>().map_err(|error| {
        GiwriError::from(ExecError::new(
            location,
            ExecErrorKind::MalformedGraphInstanceId {
                value: value.to_owned(),
                detail: error.to_string(),
            },
        ))
    })?;
    if id.kind() != RecordKind::GraphInstance {
        return Err(mismatched(
            location,
            value,
            "GraphInstance",
            id.kind().keyword(),
        ));
    }
    let instance = recorded
        .graph_instances
        .iter()
        .find(|instance| instance.id() == id)
        .ok_or_else(|| {
            GiwriError::from(ExecError::new(
                location,
                ExecErrorKind::UnknownGraphInstance(value.to_owned()),
            ))
        })?;
    Ok((id, instance))
}

fn validate_revision_association(
    recorded: &Recorded,
    instance: &GraphInstanceRecord,
    location: &str,
) -> Result<(), GiwriError> {
    if let Some(revision_id) = instance.ritual_revision() {
        let typed_revision = RitualRevisionId::adopt(location, revision_id)
            .expect("GraphInstanceRecord validates its RitualRevision family on construction");
        let revision = recorded
            .definition_history
            .revision(typed_revision)
            .ok_or_else(|| {
                corrupt_provenance(location, "GraphInstance names no admitted RitualRevision")
            })?;
        let normalized = revision.normalized();
        if normalized.ritual() != instance.normalized_ritual()
            || normalized.fault_overlay() != instance.normalized_fault_overlay()
            || normalized.run_metadata() != instance.normalized_run_metadata()
        {
            return Err(corrupt_provenance(
                location,
                "GraphInstance's semantic RitualRevision association does not match its pinned authored domains",
            ));
        }
    }
    Ok(())
}

fn graph_instance_links<'a>(
    recorded: &'a Recorded,
    id: RecordId,
    instance: &GraphInstanceRecord,
    location: &str,
) -> Result<(&'a ExecutionContinuationRecord, &'a CaptureRecord), GiwriError> {
    let roots: Vec<_> = recorded
        .continuations
        .iter()
        .filter(|continuation| {
            continuation.graph_instance() == id
                && continuation.parent().is_none()
                && continuation.frontier().is_none()
        })
        .collect();
    let [continuation] = roots.as_slice() else {
        return Err(corrupt_provenance(
            location,
            "GraphInstance does not have exactly one admitted root continuation",
        ));
    };
    let capture = recorded
        .captures
        .iter()
        .find(|capture| capture.id() == instance.admission_capture())
        .ok_or_else(|| corrupt_provenance(location, "GraphInstance names no admission Capture"))?;
    if capture.tree() != instance.admission_tree()
        || !matches!(
            capture.authority().invocation(),
            InvocationCause::InstanceAdmission { .. }
        )
    {
        return Err(corrupt_provenance(
            location,
            "GraphInstance admission Capture does not agree with its pinned tree and cause",
        ));
    }
    Ok((*continuation, capture))
}

fn pinned_instance_text(
    recorded: &Recorded,
    instance: &GraphInstanceRecord,
    location: &str,
) -> Result<(String, String), GiwriError> {
    let definition = recorded
        .content
        .load(&instance.definition_text())
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    let configuration = recorded
        .content
        .load(&instance.effective_configuration())
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    let definition_text = String::from_utf8(definition)
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    let configuration_text = String::from_utf8(configuration)
        .map_err(|error| corrupt_provenance(location, &error.to_string()))?;
    Ok((definition_text, configuration_text))
}

fn graph_instance_branch(
    recorded: &Recorded,
    branch: &giwri_engine::BranchRecovery,
) -> Result<WhyGraphInstanceBranch, GiwriError> {
    let mut activations = Vec::new();
    for activation in branch.activation_records() {
        let provenance = activation_provenance(recorded, activation)?;
        activations.push(WhyGraphInstanceActivation {
            continuation: activation.continuation().to_string(),
            activation: activation.activation_id().to_string(),
            summon: activation.summon().as_str().to_owned(),
            state: branch
                .frontier()
                .of(activation.activation_id())
                .keyword()
                .to_owned(),
            provenance,
        });
    }
    activations.sort_by(|left, right| left.activation.cmp(&right.activation));

    let segments = branch
        .segments()
        .iter()
        .map(|segment| {
            let records = segment.record_ids();
            let owner = continuation_record_id(segment.continuation());
            let direct_activations = branch
                .activation_records()
                .iter()
                .filter(|activation| {
                    activation.continuation() == owner && records.contains(&activation.id())
                })
                .map(|activation| activation.id().to_string())
                .collect();
            // Recovery admits a Waking to this direct segment only after
            // validating its continuation owner against the segment.
            let wakings = records
                .iter()
                .filter(|id| id.kind() == RecordKind::Waking)
                .map(ToString::to_string)
                .collect();
            WhyContinuationSegment {
                continuation: continuation_record_id(segment.continuation()).to_string(),
                records: records.iter().map(ToString::to_string).collect(),
                activations: direct_activations,
                wakings,
            }
        })
        .collect();
    let lineage = branch
        .segments()
        .iter()
        .map(|segment| continuation_record_id(segment.continuation()).to_string())
        .collect();
    Ok(WhyGraphInstanceBranch {
        leaf: continuation_record_id(branch.continuation()).to_string(),
        lineage,
        segments,
        activations,
    })
}

fn continuation_record_id(continuation: giwri_domain::ExecutionContinuationId) -> RecordId {
    RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("an ExecutionContinuationId is a valid typed record identity")
}

fn why_graph_instance_source(source: &GraphInstanceSource) -> WhyGraphInstanceSource {
    match source {
        GraphInstanceSource::ProjectRelative {
            path,
            captured_kind,
            captured_value,
            matches_loaded_text,
        } => WhyGraphInstanceSource {
            kind: "project_relative".to_owned(),
            path: path.as_str().to_owned(),
            captured_kind: captured_kind.map(|kind| kind.as_str().to_owned()),
            captured_value: captured_value.map(|value| value.to_string()),
            matches_loaded_text: *matches_loaded_text,
        },
        GraphInstanceSource::ExternalLocalPath(path) => WhyGraphInstanceSource {
            kind: "external_local_path".to_owned(),
            path: giwri_engine::source_path_spelling(path),
            captured_kind: None,
            captured_value: None,
            matches_loaded_text: None,
        },
    }
}

/// Renders a `GraphInstance` and its immutable Activation origins.
#[must_use]
pub fn render_graph_instance(answer: &WhyGraphInstance) -> String {
    let mut lines = vec![format!(
        "graph instance {} started at {} ms UTC ({})",
        answer.graph_instance, answer.started_at_utc_ms, answer.clock_quality
    )];
    lines.push(format!("  root continuation: {}", answer.continuation));
    lines.push(format!(
        "  project {} through admission Capture {} (tree {})",
        answer.project, answer.admission_capture, answer.admission_tree
    ));
    lines.push(format!(
        "  source snapshot {} from {} path '{}'",
        answer.definition_text.identity, answer.source.kind, answer.source.path
    ));
    if let Some(matches) = answer.source.matches_loaded_text {
        lines.push(format!(
            "  admission Capture source bytes {} the loaded snapshot",
            if matches { "match" } else { "do not match" }
        ));
    }
    lines.push(format!(
        "  Ritual {}, graph {}, effective configuration {}",
        answer.normalized_ritual, answer.elaborated_graph, answer.effective_configuration.identity
    ));
    lines.push(format!(
        "  executor profile {}, GIWRI {}",
        answer.executor_profile, answer.giwri_version
    ));
    if let Some(revision) = &answer.ritual_revision {
        lines.push(format!("  semantic history association: {revision}"));
    }
    if !answer.continuations.is_empty() {
        lines.push("  continuation tree:".to_owned());
        for continuation in &answer.continuations {
            match &continuation.parent {
                Some(parent) => lines.push(format!(
                    "    {} is a child of {}",
                    continuation.continuation, parent
                )),
                None => lines.push(format!("    {} is the root", continuation.continuation)),
            }
            if let Some(frontier) = &continuation.frontier {
                lines.push(format!(
                    "      parent cut: {} direct record(s) [{}]",
                    frontier.len(),
                    frontier.join(", ")
                ));
            }
        }
    }
    if !answer.branches.is_empty() {
        for branch in &answer.branches {
            lines.push(format!(
                "  branch leaf {} through [{}]:",
                branch.leaf,
                branch.lineage.join(" -> ")
            ));
            for segment in &branch.segments {
                lines.push(format!(
                    "    continuation {}: {} direct record(s), {} Activation(s), {} Waking(s)",
                    segment.continuation,
                    segment.records.len(),
                    segment.activations.len(),
                    segment.wakings.len()
                ));
                if !segment.activations.is_empty() {
                    lines.push(format!(
                        "      Activations: {}",
                        segment.activations.join(", ")
                    ));
                }
                if !segment.wakings.is_empty() {
                    lines.push(format!("      Wakings: {}", segment.wakings.join(", ")));
                }
            }
            if branch.activations.is_empty() {
                lines.push("    no Activation visits were recorded on this branch".to_owned());
            } else {
                for activation in &branch.activations {
                    render_graph_instance_activation(&mut lines, activation, "    ");
                }
            }
        }
    } else if answer.activations.is_empty() {
        lines.push("  no Activation visits were recorded".to_owned());
    } else {
        lines.push("  Activations:".to_owned());
        for activation in &answer.activations {
            render_graph_instance_activation(&mut lines, activation, "    ");
        }
    }
    lines.join("\n")
}

fn render_graph_instance_activation(
    lines: &mut Vec<String>,
    activation: &WhyGraphInstanceActivation,
    indent: &str,
) {
    lines.push(format!(
        "{indent}{} '{}' is '{}' (created by {})",
        activation.activation, activation.summon, activation.state, activation.continuation
    ));
    match activation.provenance.origin.as_str() {
        "entry" => lines.push(format!(
            "{indent}  entry root: {} ({})",
            if activation.provenance.selected == Some(true) {
                "selected"
            } else {
                "not selected"
            },
            activation
                .provenance
                .selection
                .as_deref()
                .unwrap_or("unknown selection rule")
        )),
        _ => {
            for edge in &activation.provenance.incoming_edges {
                lines.push(format!(
                    "{indent}  <- {} ({}) {}",
                    edge.producer,
                    edge.producer_kind,
                    if edge.activated {
                        "satisfied the AND-join"
                    } else {
                        "did not satisfy the AND-join"
                    }
                ));
            }
        }
    }
}
