//! `why activation` for a consumer-declared (0.6) Activation: the
//! `AdmissionDecision` that admitted it, read off the recorded facts alone —
//! its kind, its visit path, the alternative that held, the anchors and the
//! fact each condition was evaluated on, every input position as admission
//! pinned it (with its resolution kind or proven absence), and its group
//! occurrence's result, stop and member claims. Nothing is re-derived from
//! the current definition: plan §5.4, "it is recorded rather than
//! recomputed, so a view never re-derives it".

use super::Recorded;
use giwri_domain::{RecordId, RecordKind};
use giwri_engine::{AdmittedCondition, AdmittedInput};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// One consumer-declared Activation's recorded admission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAdmission {
    /// The `AdmissionDecision` record.
    pub decision: String,
    /// `when`, `first_visit` or `again`.
    pub kind: String,
    /// The Activation's visit path (`review#2/plan#1`), empty at the root.
    pub scope: String,
    /// The `LoopVisit` records of that path, outermost first; a loop entry's
    /// last is the visit it opened.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visits: Vec<String>,
    /// The alternative that held, one rendered condition each; empty for an
    /// alternative with no condition (an entry, or an implicit inputs one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternative: Vec<String>,
    /// The settled facts it was admitted on.
    pub anchors: Vec<WhyAdmittedFact>,
    /// The fact each condition was evaluated on, in condition order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<WhyAdmissionEvidence>,
    /// Every input position as admission pinned it: the authored inputs,
    /// then stdin, then a loop entry's state selections.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<WhyAdmittedInput>,
    /// The group occurrence this Activation is a member of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<WhyGroupMembership>,
}

/// A fact named by an admission, with what it is a fact of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAdmittedFact {
    pub fact: String,
    /// The Summon, group or exhausted loop entry it is a fact of.
    pub of: String,
}

/// The settled fact one condition read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAdmissionEvidence {
    pub fact: WhyAdmittedFact,
    /// The fate that settled an Activation fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fate: Option<String>,
    /// The `WakingResult` a detail or attempt test read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waking_result: Option<String>,
}

/// One pinned input position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyAdmittedInput {
    pub position: usize,
    /// `value`, `absent`, `given`, `visit_number` or `visit_limit`.
    pub kind: String,
    /// The producer fact a `value` reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<WhyAdmittedFact>,
    /// How a `value` was reached: `same_visit`, `previous_visit`,
    /// `enclosing_scope` or `exited_loop`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// The classifier occurrence that decided a guarded position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<WhyGuardProof>,
    /// A `visit_number`'s ordinal, or a `visit_limit`'s budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// The `LoopVisit` a `visit_number` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visit: Option<String>,
}

/// A guard proof as recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGuardProof {
    pub classifier: String,
    pub classification: String,
    pub label: String,
    pub selected: bool,
}

/// A member's group occurrence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhyGroupMembership {
    pub group: String,
    /// The occurrence's `GroupResult`, once every member settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Its order-free outcome set; empty is a resolved occurrence no
    /// outcome holds on.
    #[serde(default)]
    pub outcomes: Vec<String>,
    /// The `GroupStop` the occurrence's result names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    /// This member's recorded claims (`launch`, `cancel`, `stop`,
    /// `settlement`), in record order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<String>,
}

impl Recorded {
    /// What a recorded fact is a fact of: an Activation's Summon, a
    /// `GroupResult`'s group, or an `Exhaustion`'s loop entry.
    fn fact_of(&self, fact: RecordId) -> WhyAdmittedFact {
        let of = match fact.kind() {
            RecordKind::Activation => self
                .activations
                .iter()
                .find(|record| record.id() == fact)
                .map(|record| record.summon().to_string()),
            RecordKind::GroupResult => self
                .group_results
                .iter()
                .find(|record| record.id() == fact)
                .map(|record| record.key().group().to_string()),
            _ => self
                .exhaustions
                .iter()
                .find(|record| record.id() == fact)
                .map(|record| format!("exhausted {}", record.loop_entry())),
        };
        WhyAdmittedFact {
            fact: fact.to_string(),
            of: of.expect("a verified admission names only recorded facts"),
        }
    }

    /// A visit path, rendered from its `LoopVisit` records.
    fn visit_text(&self, visits: &[RecordId]) -> String {
        visits
            .iter()
            .map(|id| {
                let visit = self
                    .loop_visits
                    .iter()
                    .find(|visit| visit.id() == *id)
                    .expect("a verified admission names only recorded visits");
                format!("{}#{}", visit.cycle_entry(), visit.ordinal())
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    /// The recorded admission of one consumer-declared Activation.
    pub(super) fn admission_of(&self, activation: RecordId) -> Option<WhyAdmission> {
        let decision = self
            .admission_decisions
            .iter()
            .find(|decision| decision.activation() == activation)?;
        let mut visits = decision.key().scope_path().to_vec();
        visits.extend(decision.visit());
        let pinned = self
            .input_sets
            .iter()
            .find(|set| set.id() == decision.resolved_inputs())
            .and_then(giwri_engine::ResolvedInputSet::admission)
            .expect("an AdmissionDecision's ResolvedInputSet is admitted with it and records its positions");
        Some(WhyAdmission {
            decision: decision.id().to_string(),
            kind: decision.kind().keyword().to_owned(),
            scope: self.visit_text(&visits),
            visits: visits.iter().map(ToString::to_string).collect(),
            alternative: decision.alternative().iter().map(condition_text).collect(),
            anchors: decision
                .key()
                .anchors()
                .iter()
                .map(|anchor| self.fact_of(*anchor))
                .collect(),
            evidence: decision
                .evidence()
                .iter()
                .map(|evidence| WhyAdmissionEvidence {
                    fact: self.fact_of(evidence.fact()),
                    fate: evidence.fate().map(|fate| fate.to_string()),
                    waking_result: evidence.waking_result().map(|result| result.to_string()),
                })
                .collect(),
            inputs: pinned
                .iter()
                .enumerate()
                .map(|(position, pin)| self.admitted_input(position, pin))
                .collect(),
            group: self.membership(activation),
        })
    }

    fn admitted_input(&self, position: usize, pin: &AdmittedInput) -> WhyAdmittedInput {
        let (kind, fact, resolution, guard, number, visit) = match pin {
            AdmittedInput::Value {
                fact,
                resolution,
                guard,
            } => (
                "value",
                Some(self.fact_of(*fact)),
                Some(resolution.keyword().to_owned()),
                guard.as_ref(),
                None,
                None,
            ),
            AdmittedInput::Absent { guard } => ("absent", None, None, guard.as_ref(), None, None),
            AdmittedInput::Given => ("given", None, None, None, None, None),
            AdmittedInput::VisitNumber { number, visit } => (
                "visit_number",
                None,
                None,
                None,
                Some(*number),
                Some(visit.to_string()),
            ),
            AdmittedInput::VisitLimit(limit) => {
                ("visit_limit", None, None, None, Some(*limit), None)
            }
        };
        WhyAdmittedInput {
            position,
            kind: kind.to_owned(),
            fact,
            resolution,
            guard: guard.map(|proof| WhyGuardProof {
                classifier: proof.classifier.to_string(),
                classification: proof.classification.to_string(),
                label: proof.label.to_string(),
                selected: proof.selected,
            }),
            number,
            visit,
        }
    }

    /// The group occurrence a member belongs to: its result once recorded,
    /// and its own claims.
    fn membership(&self, activation: RecordId) -> Option<WhyGroupMembership> {
        let result = self
            .group_results
            .iter()
            .find(|result| result.members().contains(&activation));
        let claims: Vec<_> = self
            .member_claims
            .iter()
            .filter(|claim| claim.member() == activation)
            .collect();
        let group = match (result, claims.first()) {
            (Some(result), _) => result.key().group(),
            (None, Some(claim)) => claim.key().group(),
            (None, None) => return None,
        };
        Some(WhyGroupMembership {
            group: group.to_string(),
            result: result.map(|result| result.id().to_string()),
            outcomes: result
                .iter()
                .flat_map(|result| result.outcomes())
                .map(ToString::to_string)
                .collect(),
            stop: result
                .and_then(giwri_engine::GroupResultRecord::stop)
                .map(|stop| stop.to_string()),
            claims: claims
                .iter()
                .map(|claim| claim.claim().keyword().to_owned())
                .collect(),
        })
    }
}

/// One recorded condition, as `why` renders it.
fn condition_text(condition: &AdmittedCondition) -> String {
    match condition {
        AdmittedCondition::Outcome { producer, any_of } => format!(
            "'{producer}' outcome in [{}]",
            any_of
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        AdmittedCondition::Disposition {
            producer,
            disposition,
        } => format!("'{producer}' disposition {}", disposition.key()),
        AdmittedCondition::Exhausted(entry) => format!("'{entry}' exhausted"),
        AdmittedCondition::Observed(test) => format!("observed {test}"),
    }
}

/// The admission lines of `why activation`'s text.
pub(super) fn render(admission: &WhyAdmission, lines: &mut Vec<String>) {
    let scope = if admission.scope.is_empty() {
        "the root scope"
    } else {
        admission.scope.as_str()
    };
    lines.push(format!(
        "  admitted ({}) in {scope} by AdmissionDecision {}",
        admission.kind, admission.decision
    ));
    if admission.alternative.is_empty() {
        lines.push("    alternative: no condition beyond its inputs".to_owned());
    } else {
        lines.push(format!(
            "    alternative: {}",
            admission.alternative.join(" and ")
        ));
    }
    for anchor in &admission.anchors {
        lines.push(format!("    anchored on {} ({})", anchor.fact, anchor.of));
    }
    for evidence in &admission.evidence {
        lines.push(format!(
            "    evaluated on {} ({}){}",
            evidence.fact.fact,
            evidence.fact.of,
            evidence
                .fate
                .as_deref()
                .map_or_else(String::new, |fate| format!(", settled by {fate}"))
        ));
    }
    for input in &admission.inputs {
        let mut line = format!("    input {}: {}", input.position, input.kind);
        if let Some(fact) = &input.fact {
            let _ = write!(line, " {} ({})", fact.fact, fact.of);
        }
        if let Some(resolution) = &input.resolution {
            let _ = write!(line, ", {resolution}");
        }
        if let Some(number) = input.number {
            let _ = write!(line, " {number}");
        }
        if let Some(guard) = &input.guard {
            let _ = write!(
                line,
                ", guarded by {} '{}' {}",
                guard.classifier,
                guard.label,
                if guard.selected {
                    "selected"
                } else {
                    "not selected"
                }
            );
        }
        lines.push(line);
    }
    if let Some(group) = &admission.group {
        lines.push(format!("    member of group '{}'", group.group));
        if let Some(result) = &group.result {
            lines.push(format!(
                "      GroupResult {result} outcomes [{}]",
                group.outcomes.join(", ")
            ));
        }
        if let Some(stop) = &group.stop {
            lines.push(format!("      stopped by GroupStop {stop}"));
        }
        if !group.claims.is_empty() {
            lines.push(format!("      claims: {}", group.claims.join(", ")));
        }
    }
}
