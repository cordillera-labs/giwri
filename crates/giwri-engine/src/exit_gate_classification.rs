//! Classification of exit-selected consumer gates.

use crate::{
    AttemptOutcome, DispositionDetail, OutcomeSelectionEvidence, SlotCandidate, SlotFailure,
    SlotObservation, TerminalClassification, classify,
};
use giwri_grammar::{GateOutcome, GateSelector, Name};
use giwri_sandbox::TerminalOutcome;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The semantic result of classifying one exit-selected gate attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitGateClassification {
    /// The terminal classification to record.
    pub classification: TerminalClassification,
    /// The selected outcome name, or `None` for a failed classification.
    pub outcome: Option<Name>,
    /// The selector evidence for `outcome`, including the physical exit code.
    pub selection: Option<OutcomeSelectionEvidence>,
    /// Shared and selected-outcome slot values, only on successful resolution.
    pub resolved_slots: Vec<SlotCandidate>,
}

/// Invalid input to [`classify_exit_gate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitGateClassificationError {
    /// The authored outcomes do not form a valid exit gate.
    InvalidGate(giwri_ritual::ExitGateError),
    /// More than one observation was supplied for the same declared slot.
    DuplicateObservation(Name),
}

impl fmt::Display for ExitGateClassificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGate(error) => error.fmt(f),
            Self::DuplicateObservation(slot) => {
                write!(f, "slot '{slot}' has duplicate observations")
            }
        }
    }
}

impl std::error::Error for ExitGateClassificationError {}

impl From<giwri_ritual::ExitGateError> for ExitGateClassificationError {
    fn from(value: giwri_ritual::ExitGateError) -> Self {
        Self::InvalidGate(value)
    }
}

/// Classify an attempt against an exit-selected gate and its observed slots.
///
/// Shared slots are observations not listed as outcome-specific by any gate
/// outcome. They are required under every claimed outcome. Slots listed by
/// another outcome are ignored for the selected outcome.
/// `observations` must contain exactly one observation for every declared
/// slot. The classifier rejects duplicate observations; omission of an
/// outcome-specific slot is detected from the selector, while omission of a
/// shared slot cannot be detected without the complete declaration set.
///
/// # Errors
///
/// Returns an error if `outcomes` is not a valid, disjoint exit gate.
pub fn classify_exit_gate(
    attempt: &AttemptOutcome,
    observations: &[SlotObservation],
    outcomes: &BTreeMap<Name, GateOutcome>,
) -> Result<ExitGateClassification, ExitGateClassificationError> {
    giwri_ritual::validate_exit_gate(outcomes)?;
    let mut seen = BTreeSet::new();
    for observation in observations {
        if !seen.insert(observation.slot().clone()) {
            return Err(ExitGateClassificationError::DuplicateObservation(
                observation.slot().clone(),
            ));
        }
    }

    let AttemptOutcome::Ended(TerminalOutcome::Exited { code }) = attempt else {
        return Ok(ExitGateClassification {
            classification: classify(attempt, observations),
            outcome: None,
            selection: None,
            resolved_slots: Vec::new(),
        });
    };

    let selected = outcomes.iter().find(|(_, outcome)| {
        matches!(&outcome.selector, GateSelector::Exit(codes) if codes.contains(code))
    });
    let Some((selected_name, selected_outcome)) = selected else {
        return Ok(ExitGateClassification {
            classification: TerminalClassification::detailed(DispositionDetail::unclaimed_exit(
                *code,
            )),
            outcome: None,
            selection: None,
            resolved_slots: Vec::new(),
        });
    };

    let outcome_specific: BTreeSet<_> = outcomes
        .values()
        .flat_map(|outcome| outcome.slots.iter().flatten().cloned())
        .collect();
    let selected_slots = selected_outcome.slots.as_ref();
    let mut required: BTreeMap<Name, SlotObservation> = observations
        .iter()
        .filter(|observation| {
            let slot = observation.slot();
            !outcome_specific.contains(slot)
                || selected_slots.is_some_and(|slots| slots.contains(slot))
        })
        .cloned()
        .map(|observation| (observation.slot().clone(), observation))
        .collect();

    if let Some(selected_slots) = selected_slots {
        for slot in selected_slots {
            required.entry(slot.clone()).or_insert_with(|| {
                SlotObservation::unsatisfied_by(slot.clone(), SlotFailure::Missing)
            });
        }
    }

    // A claimed exit is a successful gate answer, including a nonzero status;
    // ask the slot contract without reclassifying its claimed code as failure.
    let successful_exit = AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 });
    let required: Vec<_> = required.into_values().collect();
    let classification = classify(&successful_exit, &required);
    let outcome = (classification.disposition() == giwri_domain::Disposition::Resolved)
        .then(|| selected_name.clone());
    let selection = outcome
        .as_ref()
        .map(|_| OutcomeSelectionEvidence::Exit { exit_code: *code });
    let resolved_slots = if outcome.is_some() {
        required
            .iter()
            .filter_map(SlotObservation::candidate)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    Ok(ExitGateClassification {
        classification,
        outcome,
        selection,
        resolved_slots,
    })
}

/// Set-valued exit classification for the 0.6 consumer-admission runtime.
///
/// This is additive to the historical singleton classifier. The caller passes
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
