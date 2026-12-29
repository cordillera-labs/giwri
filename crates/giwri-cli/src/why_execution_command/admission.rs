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
use giwri_engine::{
    AdmittedCondition, AdmittedInput, ExpansionInstanceRecord, MappedOccurrenceRecord,
};
use std::fmt::Write as _;

/// The recorded admission's shapes are the runtime overlay's (plan §7.4),
/// defined once in `giwri-protocol`.
pub use giwri_protocol::{
    OverlayAdmission as WhyAdmission, OverlayEvidence as WhyAdmissionEvidence,
    OverlayFact as WhyAdmittedFact, OverlayGuard as WhyGuardProof,
    OverlayInput as WhyAdmittedInput, OverlayMembership as WhyGroupMembership,
};

impl Recorded {
    /// What a recorded fact is a fact of: an Activation's Summon, a
    /// `GroupResult`'s group, an `ExpansionInstance`'s site, a member of one,
    /// a `GatherResolution`'s Gather, or an `Exhaustion`'s loop entry.
    pub(super) fn fact_of(&self, fact: RecordId) -> WhyAdmittedFact {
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
            RecordKind::ExpansionInstance => self
                .populations
                .expansions
                .iter()
                .find(|record| record.id() == fact)
                .map(|record| record.parts().key.consumer().to_string()),
            RecordKind::MappedOccurrence => {
                self.member(fact)
                    .zip(self.expansion_of(fact))
                    .map(|(member, expansion)| {
                        giwri_protocol::mapped_name(
                            expansion.parts().key.consumer().as_str(),
                            member.key(),
                        )
                    })
            }
            RecordKind::GatherResolution => self
                .populations
                .gathers
                .iter()
                .find(|record| record.id() == fact)
                .map(|record| record.parts().key.consumer().to_string()),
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

    /// The recorded member `occurrence` names.
    pub(super) fn member(&self, occurrence: RecordId) -> Option<&MappedOccurrenceRecord> {
        self.populations
            .members
            .iter()
            .find(|record| record.id() == occurrence)
    }

    /// The member of an expansion `activation` runs: a template's Activation
    /// is anchored on its member's occurrence.
    pub(super) fn member_run_by(&self, activation: RecordId) -> Option<&MappedOccurrenceRecord> {
        self.admission_decisions
            .iter()
            .find(|decision| decision.activation() == activation)?
            .key()
            .anchors()
            .iter()
            .find_map(|anchor| self.member(*anchor))
    }

    /// The expansion the recorded member `occurrence` belongs to.
    fn expansion_of(&self, occurrence: RecordId) -> Option<&ExpansionInstanceRecord> {
        let expansion = self.member(occurrence)?.expansion();
        self.populations
            .expansions
            .iter()
            .find(|record| record.id() == expansion)
    }

    /// A visit path, rendered from its `LoopVisit` records.
    pub(super) fn visit_text(&self, visits: &[RecordId]) -> String {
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
        self.admission_in(activation, &|_| true)
    }

    /// The recorded admission of one consumer-declared Activation, with
    /// its group occurrence read only from the records `visible` admits:
    /// one selected lineage's, for the runtime overlay.
    pub(super) fn admission_in(
        &self,
        activation: RecordId,
        visible: &dyn Fn(RecordId) -> bool,
    ) -> Option<WhyAdmission> {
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
            group: self.membership(activation, visible),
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
    fn membership(
        &self,
        activation: RecordId,
        visible: &dyn Fn(RecordId) -> bool,
    ) -> Option<WhyGroupMembership> {
        let result = self
            .group_results
            .iter()
            .find(|result| visible(result.id()) && result.members().contains(&activation));
        let claims: Vec<_> = self
            .member_claims
            .iter()
            .filter(|claim| visible(claim.id()) && claim.member() == activation)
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
