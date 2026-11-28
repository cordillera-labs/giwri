//! The one branch-level pin walker (plan item 2.2).

use giwri_protocol::{OverlayActivation, OverlayCohort};

/// How a consumer used a fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UseKind {
    Anchor,
    Evidence,
    Input,
    Guard,
    Member,
}

/// One recorded use of a fact by a consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Use {
    pub(super) consumer: String,
    pub(super) fact: String,
    pub(super) by: UseKind,
    pub(super) position: Option<usize>,
}

/// A recorded `Exhaustion`, as a consumer of the facts it was recorded on.
pub(super) struct ExhaustionUse<'a> {
    pub(super) exhaustion: &'a str,
    pub(super) anchors: &'a [String],
}

/// Every use the consumers of one branch recorded.
pub(super) struct BranchPins {
    uses: Vec<Use>,
}

impl BranchPins {
    pub(super) fn of(
        _activations: &[OverlayActivation],
        _cohorts: &[OverlayCohort],
        _exhaustions: &[ExhaustionUse<'_>],
    ) -> Self {
        Self { uses: Vec::new() }
    }

    pub(super) fn forward<'s>(&'s self, fact: &'s str) -> impl Iterator<Item = &'s Use> + 's {
        self.uses.iter().filter(move |item| item.fact == fact)
    }

    pub(super) fn backward<'s>(&'s self, consumer: &'s str) -> impl Iterator<Item = &'s Use> + 's {
        self.uses.iter().filter(move |item| item.consumer == consumer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{RecordId, RecordKind};
    use giwri_protocol::{OverlayAdmission, OverlayEvidence, OverlayFact, OverlayGuard, OverlayInput};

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

    fn consumer(id: &str, admission: OverlayAdmission) -> OverlayActivation {
        OverlayActivation {
            activation: id.to_owned(),
            node: "consumer".to_owned(),
            scope: String::new(),
            state: "settled".to_owned(),
            result: None,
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
        let admission = OverlayAdmission {
            decision: "admission_decision:x".to_owned(),
            kind: "when".to_owned(),
            scope: String::new(),
            visits: Vec::new(),
            alternative: vec!["'producer' outcome in [go]".to_owned()],
            anchors: vec![fact(&unrecorded, "producer")],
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
            group: None,
        };
        let activations = [
            consumer(&reader, admission),
            consumer(
                &other,
                OverlayAdmission {
                    decision: "admission_decision:y".to_owned(),
                    kind: "when".to_owned(),
                    scope: String::new(),
                    visits: Vec::new(),
                    alternative: Vec::new(),
                    anchors: Vec::new(),
                    evidence: Vec::new(),
                    inputs: Vec::new(),
                    group: None,
                },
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
        let pins = BranchPins::of(&activations, &[cohort], &[exhaustion]);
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
        // Backward, the same walker yields one consumer's own uses.
        assert_eq!(pins.backward(&reader).count(), 4);
        assert_eq!(pins.backward(&other).count(), 0);
    }
}
