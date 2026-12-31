//! The one branch-level pin walker (plan item 2.2): every use the
//! consumers of one selected branch recorded, read off their recorded
//! admissions and nothing else.
//!
//! A fact never names its consumers (the pull model), so "what used this
//! fact" is a scan of what consumers recorded about it: each admitted
//! Activation's `AdmissionDecision` anchors and evidence and its
//! `ResolvedInputSet` pins (as `why activation` renders them), each
//! `GroupResult`'s or `GatherResolution`'s counted members, each
//! `ExpansionInstance`'s collection, and each `Exhaustion`'s decision-point
//! anchors. `--trace` reads the same pins backward from one consumer, and
//! `why fact` forward to one fact. The walker is never handed the
//! producer's own records, so forward use cannot consult them. The scan is
//! linear in the branch's facts and is computed on demand
//! (`FUTURE_SCALING_CONCERNS.md`, "Forward use is a scan").

use giwri_protocol::{OverlayActivation, OverlayCohort, OverlayExpansion, OverlayInput};
use std::collections::HashMap;

/// How a consumer used a fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UseKind {
    /// Admitted on it, or recorded on it (an `Exhaustion`'s decision point).
    Anchor,
    /// A condition of the admitted alternative was evaluated on it.
    Evidence,
    /// An input position pinned it.
    Input,
    /// It is the classifier occurrence that decided a guarded position.
    Guard,
    /// A `GroupResult` or `GatherResolution` counted it as a member.
    Member,
    /// An `ExpansionInstance` mapped the collection it resolved.
    Collection,
}

impl UseKind {
    /// The reported spelling.
    pub(super) const fn keyword(self) -> &'static str {
        match self {
            Self::Anchor => "anchor",
            Self::Evidence => "evidence",
            Self::Input => "input",
            Self::Guard => "guard",
            Self::Member => "member",
            Self::Collection => "collection",
        }
    }
}

/// One recorded use of a fact by a consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Use {
    /// The consumer's record: an Activation, `GroupResult`,
    /// `GatherResolution`, `ExpansionInstance` or `Exhaustion`.
    pub(super) consumer: String,
    /// The fact it used.
    pub(super) fact: String,
    pub(super) by: UseKind,
    /// The input position, or the evidence's condition position.
    pub(super) position: Option<usize>,
}

/// A recorded `Exhaustion`, as a consumer of the facts it was recorded on.
pub(super) struct ExhaustionUse<'a> {
    pub(super) exhaustion: &'a str,
    pub(super) anchors: &'a [String],
}

/// Every use the consumers of one branch recorded, and each admitted
/// Activation's pinned positions.
pub(super) struct BranchPins<'a> {
    uses: Vec<Use>,
    positions: HashMap<&'a str, &'a [OverlayInput]>,
}

impl<'a> BranchPins<'a> {
    /// The uses recorded by one branch's admitted Activations, expansions,
    /// cohort results and exhaustions, in that order, each consumer's in
    /// record order: anchors, evidence, then input positions. A member is
    /// anchored on its occurrence, which is a use of the expansion that
    /// recorded it.
    pub(super) fn of(
        activations: &'a [OverlayActivation],
        expansions: &[OverlayExpansion],
        cohorts: &[OverlayCohort],
        exhaustions: &[ExhaustionUse<'_>],
    ) -> Self {
        let mut uses = Vec::new();
        let mut positions = HashMap::new();
        let mut record = |consumer: &str, fact: &str, by, position| {
            uses.push(Use {
                consumer: consumer.to_owned(),
                fact: fact.to_owned(),
                by,
                position,
            });
        };
        for activation in activations {
            let consumer = activation.activation.as_str();
            let admission = &activation.admission;
            positions.insert(consumer, admission.inputs.as_slice());
            for anchor in &admission.anchors {
                record(consumer, &anchor.fact, UseKind::Anchor, None);
            }
            if let Some(member) = &activation.member {
                record(consumer, &member.expansion, UseKind::Anchor, None);
            }
            for (position, evidence) in admission.evidence.iter().enumerate() {
                record(
                    consumer,
                    &evidence.fact.fact,
                    UseKind::Evidence,
                    Some(position),
                );
            }
            for input in &admission.inputs {
                if let Some(fact) = &input.fact {
                    record(consumer, &fact.fact, UseKind::Input, Some(input.position));
                }
                if let Some(guard) = &input.guard {
                    record(
                        consumer,
                        &guard.classifier,
                        UseKind::Guard,
                        Some(input.position),
                    );
                }
            }
        }
        for expansion in expansions {
            record(
                &expansion.expansion,
                &expansion.producer.fact,
                UseKind::Collection,
                None,
            );
        }
        for cohort in cohorts {
            for member in &cohort.members {
                record(&cohort.result, member, UseKind::Member, None);
            }
        }
        for exhaustion in exhaustions {
            for anchor in exhaustion.anchors {
                record(exhaustion.exhaustion, anchor, UseKind::Anchor, None);
            }
        }
        Self { uses, positions }
    }

    /// Every recorded use of `fact`.
    pub(super) fn forward<'s>(&'s self, fact: &'s str) -> impl Iterator<Item = &'s Use> + 's {
        self.uses.iter().filter(move |item| item.fact == fact)
    }

    /// One admitted Activation's pinned positions, in position order: the
    /// walk backward from a consumer. Its fact positions are exactly its
    /// [`UseKind::Input`] uses.
    pub(super) fn backward(&self, consumer: &str) -> &'a [OverlayInput] {
        self.positions.get(consumer).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{RecordId, RecordKind};
    use giwri_protocol::{
        OverlayAdmission, OverlayEvidence, OverlayFact, OverlayGuard, OverlayInput, OverlayMember,
    };

    fn fact(id: &str, of: &str) -> OverlayFact {
        OverlayFact {
            fact: id.to_owned(),
            of: of.to_owned(),
        }
    }

    fn input(position: usize, kind: &str, read: Option<&str>) -> OverlayInput {
        OverlayInput {
            position,
            kind: kind.to_owned(),
            fact: read.map(|id| fact(id, "producer")),
            resolution: read.map(|_| "same_visit".to_owned()),
            guard: None,
            number: None,
            visit: None,
        }
    }

    /// An admission on `anchors` that read nothing.
    fn admission(decision: &str, kind: &str, anchors: Vec<OverlayFact>) -> OverlayAdmission {
        OverlayAdmission {
            decision: decision.to_owned(),
            kind: kind.to_owned(),
            scope: String::new(),
            visits: Vec::new(),
            alternative: Vec::new(),
            anchors,
            evidence: Vec::new(),
            inputs: Vec::new(),
            group: None,
        }
    }

    fn consumer(id: &str, admission: OverlayAdmission) -> OverlayActivation {
        OverlayActivation {
            activation: id.to_owned(),
            node: "consumer".to_owned(),
            scope: String::new(),
            member: None,
            state: "settled".to_owned(),
            result: None,
            attempts: None,
            reused_from: None,
            caches: Vec::new(),
            admission,
            timing_dependent: Vec::new(),
        }
    }

    /// Forward use is read off consumers' admissions alone: the fact here
    /// has no record of any kind, and the walker still finds every use,
    /// because it is never asked about the producer side at all.
    #[test]
    fn forward_use_reads_only_consumers_admissions() {
        let unrecorded = RecordId::generate(RecordKind::Activation).to_string();
        let classifier = RecordId::generate(RecordKind::Activation).to_string();
        let reader = RecordId::generate(RecordKind::Activation).to_string();
        let other = RecordId::generate(RecordKind::Activation).to_string();
        let mut guarded = input(1, "absent", None);
        guarded.guard = Some(OverlayGuard {
            classifier: classifier.clone(),
            classification: "activation_resolution:x".to_owned(),
            label: "pick".to_owned(),
            selected: false,
        });
        let read = OverlayAdmission {
            alternative: vec!["'producer' outcome in [go]".to_owned()],
            evidence: vec![OverlayEvidence {
                fact: fact(&unrecorded, "producer"),
                fate: None,
                waking_result: None,
            }],
            inputs: vec![
                input(0, "value", Some(&unrecorded)),
                guarded,
                input(2, "given", None),
            ],
            ..admission(
                "admission_decision:x",
                "when",
                vec![fact(&unrecorded, "producer")],
            )
        };
        let activations = [
            consumer(&reader, read),
            consumer(
                &other,
                admission("admission_decision:y", "when", Vec::new()),
            ),
        ];
        let cohort = OverlayCohort {
            result: "group_result:x".to_owned(),
            group: "g".to_owned(),
            scope: String::new(),
            outcomes: Vec::new(),
            members: vec![unrecorded.clone()],
            stop: None,
        };
        let anchors = [unrecorded.clone()];
        let exhaustion = ExhaustionUse {
            exhaustion: "exhaustion:x",
            anchors: &anchors,
        };
        let pins = BranchPins::of(&activations, &[], &[cohort], &[exhaustion]);
        let found: Vec<(&str, UseKind, Option<usize>)> = pins
            .forward(&unrecorded)
            .map(|item| (item.consumer.as_str(), item.by, item.position))
            .collect();
        assert_eq!(
            found,
            [
                (reader.as_str(), UseKind::Anchor, None),
                (reader.as_str(), UseKind::Evidence, Some(0)),
                (reader.as_str(), UseKind::Input, Some(0)),
                ("group_result:x", UseKind::Member, None),
                ("exhaustion:x", UseKind::Anchor, None),
            ]
        );
        let guard: Vec<_> = pins.forward(&classifier).collect();
        assert_eq!(guard.len(), 1);
        assert_eq!((guard[0].by, guard[0].position), (UseKind::Guard, Some(1)));
        // Backward, the same walker yields one consumer's own positions.
        let positions: Vec<usize> = pins
            .backward(&reader)
            .iter()
            .map(|input| input.position)
            .collect();
        assert_eq!(positions, [0, 1, 2]);
        assert_eq!(pins.backward(&other).len(), 0);
        assert_eq!(pins.backward("activation:unadmitted").len(), 0);
        let spelled: Vec<&str> = [
            UseKind::Anchor,
            UseKind::Evidence,
            UseKind::Input,
            UseKind::Guard,
            UseKind::Member,
            UseKind::Collection,
        ]
        .into_iter()
        .map(UseKind::keyword)
        .collect();
        assert_eq!(
            spelled,
            [
                "anchor",
                "evidence",
                "input",
                "guard",
                "member",
                "collection"
            ]
        );
    }

    /// An expansion uses the collection it mapped, and each member the
    /// expansion its own anchor, a `MappedOccurrence`, was recorded with.
    #[test]
    fn a_membership_is_used_through_its_expansion() {
        let mut member = consumer(
            "activation:member",
            admission(
                "admission_decision:x",
                "member",
                vec![fact("mapped_occurrence:x", "each[\"a\"]")],
            ),
        );
        member.member = Some(OverlayMember {
            expansion: "expansion_instance:x".to_owned(),
            occurrence: "mapped_occurrence:x".to_owned(),
            key: "a".to_owned(),
        });
        let expansion = OverlayExpansion {
            expansion: "expansion_instance:x".to_owned(),
            site: "each".to_owned(),
            scope: String::new(),
            producer: fact("activation:split", "split"),
            disposition: "resolved".to_owned(),
            detail: None,
            members: vec!["a".to_owned()],
        };
        let activations = [member];
        let pins = BranchPins::of(&activations, &[expansion], &[], &[]);
        for (used, consumer, by) in [
            (
                "activation:split",
                "expansion_instance:x",
                UseKind::Collection,
            ),
            ("expansion_instance:x", "activation:member", UseKind::Anchor),
        ] {
            let found: Vec<_> = pins
                .forward(used)
                .map(|item| (item.consumer.as_str(), item.by))
                .collect();
            assert_eq!(found, [(consumer, by)]);
        }
    }
}
