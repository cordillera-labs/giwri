use super::{
    ActivationId, ExecError, ExecErrorKind, GiwriError, Recorded, RecordedQuestion, ReuseDecision,
    resolve_activation,
};
use giwri_engine::{ActivationOrigin, ActivationRecord};
use giwri_ritual::ProducerKind;
use serde::{Deserialize, Serialize};

/// One recorded attempt at an Activation, in attempt-ordinal order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAttempt {
    pub ordinal: u32,
    pub waking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_waking: Option<String>,
    /// The disposition its `WakingResult` recorded, absent when it recorded
    /// none — which is potential execution, never failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposition: Option<String>,
}

/// How the Activation was settled, when its recorded facts settled it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyResolution {
    pub record: String,
    /// Whether `basis` names the attempt whose values these are
    /// (`"waking"`) or the prior resolution they were substituted from
    /// (`"substitution"`).
    ///
    /// Its own member rather than something a reader infers from the spelling
    /// of `basis`: a consumer routing on which kind of basis this is should
    /// read a field that says so, not parse an identity.
    pub basis_kind: String,
    pub basis: String,
}

/// What exact-reuse planning decided for one Activation.
///
/// Present exactly when a decision was recorded, which is exactly when no
/// other record could state the answer. A Summon declaring `reuse = "never"`
/// has none: the resolved keyword says the decision was made by declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyReuse {
    pub record: String,
    /// `"hit"` or `"miss"`.
    pub outcome: String,
    /// The execution contract the decision was reached against, absent when
    /// the provider could not identify the userspace it realized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The prior resolution substituted, present exactly for a hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// How many distinct slot-value vectors the eligible sources held, present
    /// exactly for a hit. More than one is recorded evidence that the `exact`
    /// assertion was false; every one of those facts is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub witnesses: Option<u32>,
    /// Which eligibility test refused, present exactly for a miss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The engine's own account of the decision.
    pub statement: String,
}

/// The answer to `why activation <activation-id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyActivation {
    pub activation: String,
    /// The frontier row's stable keyword, as [`giwri_engine::FrontierState::keyword`]
    /// states it.
    pub state: String,
    /// The engine's own account of that row.
    pub statement: String,
    pub terminal: bool,
    pub authorizes_attempt: bool,
    pub attempts: Vec<WhyAttempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<WhyResolution>,
    /// What exact-reuse planning decided, absent when no decision was recorded
    /// — which is what a `reuse = "never"` Summon looks like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse: Option<WhyReuse>,
    /// The contradiction that terminalized it, present only for an
    /// `input_conflicted` Activation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<WhyConflictSummary>,
    /// The durable run and scheduler origin, when this Activation belongs to
    /// a provenance-bearing `GraphInstance`. Older histories omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<WhyActivationProvenance>,
}

/// The immutable run and scheduler origin recorded for one Activation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyActivationProvenance {
    pub graph_instance: String,
    pub continuation: String,
    pub summon: String,
    /// `entry` or `incoming_edges`.
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incoming_edges: Vec<WhyActivationEdge>,
}

/// One declared predecessor in the scheduler's recorded AND-join.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyActivationEdge {
    pub producer: String,
    pub producer_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_activation: Option<String>,
    pub activated: bool,
}

/// The short form of a contradiction: which record witnesses it, and which
/// nodes disagree. The whole witness is `why input-conflict`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyConflictSummary {
    pub record: String,
    pub nodes: Vec<String>,
}

fn conflict_summary(recorded: &Recorded, activation: ActivationId) -> Option<WhyConflictSummary> {
    recorded
        .conflicts
        .iter()
        .find(|conflict| conflict.activation() == activation)
        .map(|conflict| WhyConflictSummary {
            record: conflict.id().to_string(),
            nodes: conflict
                .witness()
                .overlaps()
                .iter()
                .map(|overlap| overlap.overlap().node().as_node().to_owned())
                .collect(),
        })
}

/// Answers `why activation <activation-id>`: the frontier row its recorded
/// facts place it on, and every attempt beneath it.
///
/// # Errors
///
/// Returns [`GiwriError`] when the identity is unreadable, names no recorded
/// Activation, or names a recorded fact of another family.
pub fn explain_activation(recorded: &Recorded, value: &str) -> Result<WhyActivation, GiwriError> {
    let id = resolve_activation(recorded, RecordedQuestion::Activation.location(), value)?;
    let state = recorded.frontier.of(id);
    let provenance = recorded
        .activations
        .iter()
        .find(|activation| activation.activation_id() == id)
        .map(|activation| activation_provenance(recorded, activation))
        .transpose()?;
    Ok(WhyActivation {
        activation: id.to_string(),
        state: state.keyword().to_owned(),
        statement: state.to_string(),
        terminal: state.is_terminal(),
        authorizes_attempt: state.authorizes_attempt(),
        attempts: recorded
            .attempts_at(id)
            .into_iter()
            .map(|waking| WhyAttempt {
                ordinal: waking.coordinates().ordinal(),
                waking: waking.waking().to_string(),
                previous_waking: waking
                    .coordinates()
                    .previous()
                    .map(|previous| previous.to_string()),
                disposition: recorded
                    .evidence_of(waking.waking())
                    .map(|evidence| evidence.disposition().key().to_owned()),
            })
            .collect(),
        resolution: recorded
            .resolutions
            .iter()
            .find(|resolution| resolution.activation() == id)
            .map(|resolution| WhyResolution {
                record: resolution.id().to_string(),
                basis_kind: resolution.basis().keyword().to_owned(),
                basis: resolution.basis().to_string(),
            }),
        reuse: recorded
            .reuse_decisions
            .iter()
            .find(|decision| decision.activation() == id)
            .map(why_reuse),
        conflict: conflict_summary(recorded, id),
        provenance,
    })
}

/// Projects the Activation's recorded origin. Kept visible to the sibling
/// `GraphInstance` projection, which embeds the same origin DTOs.
pub(super) fn activation_provenance(
    recorded: &Recorded,
    activation: &ActivationRecord,
) -> Result<WhyActivationProvenance, GiwriError> {
    let continuation = recorded
        .continuations
        .iter()
        .find(|continuation| continuation.id() == activation.continuation())
        .ok_or_else(|| corrupt_provenance("why.activation", "Activation names no continuation"))?;
    let instance_id = continuation.graph_instance();
    let graph_instance = recorded
        .graph_instances
        .iter()
        .find(|instance| instance.id() == instance_id)
        .ok_or_else(|| {
            corrupt_provenance("why.activation", "continuation names no GraphInstance")
        })?;
    let convert_edge = |edge: &giwri_engine::ActivationEdgeOrigin| WhyActivationEdge {
        producer: edge.producer().as_str().to_owned(),
        producer_kind: match edge.producer_kind() {
            ProducerKind::Summon => "summon",
            ProducerKind::Gather => "gather",
        }
        .to_owned(),
        source_activation: edge.source_activation().map(|source| source.to_string()),
        activated: edge.activated(),
    };
    let (origin, selected, selection, incoming_edges) = match activation.origin() {
        ActivationOrigin::Entry {
            selected,
            selection,
        } => (
            "entry",
            Some(*selected),
            Some(
                match selection {
                    giwri_engine::EntrySelectionSource::Explicit => "explicit",
                    giwri_engine::EntrySelectionSource::AutomaticSoleEntry => {
                        "automatic_sole_entry"
                    }
                }
                .to_owned(),
            ),
            Vec::new(),
        ),
        ActivationOrigin::IncomingEdges(edges) => (
            "incoming_edges",
            None,
            None,
            edges.iter().map(convert_edge).collect(),
        ),
    };
    if let ActivationOrigin::IncomingEdges(edges) = activation.origin() {
        for edge in edges {
            if let Some(source) = edge.source_activation()
                && !recorded.activations.iter().any(|candidate| {
                    candidate.activation_id() == source
                        && recorded.continuations.iter().any(|candidate_continuation| {
                            candidate_continuation.id() == candidate.continuation()
                                && candidate_continuation.graph_instance() == instance_id
                        })
                })
            {
                return Err(corrupt_provenance(
                    "why.activation",
                    "incoming edge names no predecessor Activation in this continuation",
                ));
            }
        }
    }
    Ok(WhyActivationProvenance {
        graph_instance: graph_instance.id().to_string(),
        continuation: continuation.id().to_string(),
        summon: activation.summon().as_str().to_owned(),
        origin: origin.to_owned(),
        selected,
        selection,
        incoming_edges,
    })
}

/// Maps malformed or dangling recorded provenance without inventing a repair.
pub(super) fn corrupt_provenance(location: &str, detail: &str) -> GiwriError {
    GiwriError::from(ExecError::new(
        location,
        ExecErrorKind::UnreadableRecordedHistory(detail.to_owned()),
    ))
}

/// One recorded exact-reuse decision, rendered.
fn why_reuse(decision: &ReuseDecision) -> WhyReuse {
    let answer = decision.answer();
    WhyReuse {
        record: decision.id().to_string(),
        outcome: answer.outcome().keyword().to_owned(),
        key: decision.key().map(|key| key.to_string()),
        source: answer.source().map(|source| source.to_string()),
        witnesses: match answer {
            giwri_engine::ReuseAnswer::Hit { witnesses, .. } => Some(witnesses),
            giwri_engine::ReuseAnswer::Miss { .. } => None,
        },
        reason: answer.reason().map(|reason| reason.keyword().to_owned()),
        statement: answer.to_string(),
    }
}

/// Renders the human-readable answer to `why activation`.
#[must_use]
pub fn render_activation(answer: &WhyActivation) -> String {
    let mut lines = vec![format!(
        "activation {}: {}",
        answer.activation, answer.statement
    )];
    lines.push(format!(
        "  frontier state '{}': {}, and {}",
        answer.state,
        if answer.terminal {
            "terminal"
        } else {
            "not terminal"
        },
        if answer.authorizes_attempt {
            "another attempt is authorized"
        } else {
            "no further attempt is authorized"
        }
    ));
    if answer.attempts.is_empty() {
        lines.push("  no Waking was ever authorized for it".to_owned());
    } else {
        lines.push("  attempts:".to_owned());
        for attempt in &answer.attempts {
            lines.push(match &attempt.disposition {
                Some(disposition) => format!(
                    "    {}: waking {} ended '{disposition}'",
                    attempt.ordinal, attempt.waking
                ),
                None => format!(
                    "    {}: waking {} recorded no result and may have executed",
                    attempt.ordinal, attempt.waking
                ),
            });
        }
    }
    if let Some(resolution) = &answer.resolution {
        lines.push(match resolution.basis_kind.as_str() {
            "substitution" => format!(
                "  resolved by exact substitution from {}, recorded as {}",
                resolution.basis, resolution.record
            ),
            _ => format!(
                "  resolved by waking {}, recorded as {}",
                resolution.basis, resolution.record
            ),
        });
    }
    if let Some(reuse) = &answer.reuse {
        lines.push(format!(
            "  exact reuse: {}, recorded as {}",
            reuse.statement, reuse.record
        ));
    }
    if let Some(conflict) = &answer.conflict {
        lines.push(format!(
            "  input conflict {} witnesses {} contradicting pair(s) at: {}",
            conflict.record,
            conflict.nodes.len(),
            conflict.nodes.join(", ")
        ));
    }
    if let Some(provenance) = &answer.provenance {
        render_activation_provenance(provenance, &mut lines);
    }
    lines.join("\n")
}

fn render_activation_provenance(provenance: &WhyActivationProvenance, lines: &mut Vec<String>) {
    lines.push(format!(
        "  belongs to GraphInstance {} through continuation {}",
        provenance.graph_instance, provenance.continuation
    ));
    if provenance.origin == "entry" {
        lines.push(format!(
            "  entry '{}' was {} ({})",
            provenance.summon,
            if provenance.selected == Some(true) {
                "selected"
            } else {
                "not selected"
            },
            provenance
                .selection
                .as_deref()
                .unwrap_or("unknown selection rule")
        ));
    } else {
        lines.push("  incoming AND-join edges:".to_owned());
        for edge in &provenance.incoming_edges {
            let source = edge.source_activation.as_deref().map_or_else(
                || "no predecessor Activation".to_owned(),
                |id| format!("Activation {id}"),
            );
            lines.push(format!(
                "    {} ({}) via {source}: {}",
                edge.producer,
                edge.producer_kind,
                if edge.activated {
                    "satisfied the join"
                } else {
                    "did not satisfy the join"
                }
            ));
        }
    }
}
