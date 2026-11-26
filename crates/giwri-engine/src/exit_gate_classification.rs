//! Classification of exit-selected consumer gates.

use crate::{
    AttemptOutcome, DispositionDetail, OutcomeSelectionEvidence, SlotCandidate, SlotFailure,
    SlotObservation, TerminalClassification, classify,
};
use giwri_grammar::{GateOutcome, GateSelector, Name};
use giwri_sandbox::TerminalOutcome;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Set-valued exit classification for the 0.6 consumer-admission runtime.
///
/// The caller passes
/// the unconditional common slot names separately from label-specific slots:
/// their union is checked only for the labels actually selected by the exit.
/// Absent outcomes means classification failed, unlike a successful empty set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeSetExitClassification {
    pub classification: TerminalClassification,
    pub outcomes: Option<BTreeSet<Name>>,
    pub selection: Option<OutcomeSelectionEvidence>,
    pub resolved_slots: Vec<SlotCandidate>,
}

/// Refusals before a set-valued classification is authorized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutcomeSetExitError {
    NonExitSelector(Name),
    CommonSlotIsConditional(Name),
    DuplicateObservation(Name),
}

impl fmt::Display for OutcomeSetExitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonExitSelector(name) => {
                write!(f, "outcome '{name}' does not use an exit selector")
            }
            Self::CommonSlotIsConditional(name) => {
                write!(f, "slot '{name}' cannot be common and outcome-specific")
            }
            Self::DuplicateObservation(name) => {
                write!(f, "slot '{name}' has duplicate observations")
            }
        }
    }
}
impl std::error::Error for OutcomeSetExitError {}

/// Classify every label matching a completed process exit in canonical order.
///
/// Exit zero with no matching label resolves with the authoritative empty
/// set. Nonzero exit is successful only if explicitly claimed; an unclaimed
/// nonzero exit is execution failure and has no outcome set.
/// All selected outcome slots are required atomically, without a winning
/// label or partial success. A non-exit physical failure cannot yield labels.
///
/// # Errors
///
/// Refuses non-exit selector families, non-disjoint common/conditional slot
/// contracts, or duplicate observations before any classification.
pub fn classify_exit_outcome_set(
    attempt: &AttemptOutcome,
    observations: &[SlotObservation],
    common_slots: &BTreeSet<Name>,
    outcomes: &BTreeMap<Name, GateOutcome>,
) -> Result<OutcomeSetExitClassification, OutcomeSetExitError> {
    let mut conditional_slots = BTreeSet::new();
    for (name, outcome) in outcomes {
        if !matches!(outcome.selector, GateSelector::Exit(_)) {
            return Err(OutcomeSetExitError::NonExitSelector(name.clone()));
        }
        conditional_slots.extend(outcome.slots.iter().flatten().cloned());
    }
    if let Some(overlap) = common_slots.intersection(&conditional_slots).next() {
        return Err(OutcomeSetExitError::CommonSlotIsConditional(
            overlap.clone(),
        ));
    }
    let mut observed = BTreeMap::new();
    for slot in observations {
        if observed.insert(slot.slot().clone(), slot.clone()).is_some() {
            return Err(OutcomeSetExitError::DuplicateObservation(
                slot.slot().clone(),
            ));
        }
    }

    let AttemptOutcome::Ended(TerminalOutcome::Exited { code }) = attempt else {
        return Ok(OutcomeSetExitClassification {
            classification: classify(attempt, observations),
            outcomes: None,
            selection: None,
            resolved_slots: Vec::new(),
        });
    };

    let selected: BTreeSet<Name> = outcomes
        .iter()
        .filter(|(_, outcome)| {
            matches!(&outcome.selector, GateSelector::Exit(codes) if codes.contains(code))
        })
        .map(|(name, _)| name.clone())
        .collect();
    if *code != 0 && selected.is_empty() {
        return Ok(OutcomeSetExitClassification {
            classification: TerminalClassification::detailed(DispositionDetail::unclaimed_exit(
                *code,
            )),
            outcomes: None,
            selection: None,
            resolved_slots: Vec::new(),
        });
    }

    let mut required = common_slots.clone();
    for label in &selected {
        if let Some(slots) = &outcomes[label].slots {
            required.extend(slots.iter().cloned());
        }
    }
    let observations: Vec<_> = required
        .iter()
        .map(|name| {
            observed.get(name).cloned().unwrap_or_else(|| {
                SlotObservation::unsatisfied_by(name.clone(), SlotFailure::Missing)
            })
        })
        .collect();
    // An exit explicitly claimed by the Ritual is a successful classifier
    // answer, irrespective of physical code, provided its slots are valid.
    let successful_exit = AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 });
    let classification = classify(&successful_exit, &observations);
    let resolved = classification.disposition() == giwri_domain::Disposition::Resolved;
    Ok(OutcomeSetExitClassification {
        outcomes: resolved.then_some(selected),
        selection: resolved.then_some(OutcomeSelectionEvidence::Exit { exit_code: *code }),
        resolved_slots: if resolved {
            observations
                .iter()
                .filter_map(SlotObservation::candidate)
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        classification,
    })
}
