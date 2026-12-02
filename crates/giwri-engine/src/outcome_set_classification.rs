//! Classification of a consumer gate into its whole outcome set, for both
//! selector families.

use crate::{
    AttemptOutcome, DispositionDetail, OutcomeContract, OutcomeSelectionEvidence, SlotCandidate,
    SlotFailure, SlotObservation, TerminalClassification, classify,
};
use giwri_domain::CanonicalJson;
use giwri_grammar::Name;
use giwri_sandbox::TerminalOutcome;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Set-valued classification for the 0.6 consumer-admission runtime.
///
/// Absent outcomes means classification failed, unlike a successful empty
/// set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeSetClassification {
    pub classification: TerminalClassification,
    pub outcomes: Option<BTreeSet<Name>>,
    pub selection: Option<OutcomeSelectionEvidence>,
    pub resolved_slots: Vec<SlotCandidate>,
}

/// Refusals before a set-valued classification is authorized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutcomeSetError {
    DuplicateObservation(Name),
}

impl fmt::Display for OutcomeSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateObservation(name) => {
                write!(f, "slot '{name}' has duplicate observations")
            }
        }
    }
}
impl std::error::Error for OutcomeSetError {}

/// Classify a completed attempt into every label `contract` selects, in
/// canonical order.
///
/// A physical failure (never launched, timeout, signal) keeps its own
/// detail. A value contract requires exit zero, so a nonzero exit is
/// `nonzero_exit`; an exit contract resolves a nonzero exit only when a
/// label claims it, and an unclaimed one is `unclaimed_exit`. Otherwise the
/// selection is [`OutcomeContract::select`], and all its required slots —
/// the common slots, among them every selector source, and the slots of
/// every selected label — must be satisfied atomically, without a winning
/// label or partial success. Exit zero with nothing selected resolves with
/// the authoritative empty set.
///
/// `values` holds the canonical JSON of each satisfied selector source; the
/// caller loads them, so classification stays pure.
///
/// # Errors
///
/// Refuses duplicate observations before any classification.
pub fn classify_outcome_set(
    attempt: &AttemptOutcome,
    observations: &[SlotObservation],
    contract: &OutcomeContract,
    values: &BTreeMap<Name, CanonicalJson>,
) -> Result<OutcomeSetClassification, OutcomeSetError> {
    let mut observed = BTreeMap::new();
    for slot in observations {
        if observed.insert(slot.slot().clone(), slot.clone()).is_some() {
            return Err(OutcomeSetError::DuplicateObservation(slot.slot().clone()));
        }
    }
    let unclassified = |classification| OutcomeSetClassification {
        classification,
        outcomes: None,
        selection: None,
        resolved_slots: Vec::new(),
    };

    let AttemptOutcome::Ended(TerminalOutcome::Exited { code }) = attempt else {
        return Ok(unclassified(classify(attempt, observations)));
    };
    let by_value = !contract.selector_sources().is_empty();
    if by_value && *code != 0 {
        return Ok(unclassified(classify(attempt, observations)));
    }
    let Some((selected, required)) = contract.select(*code, values) else {
        return Ok(unclassified(TerminalClassification::detailed(
            DispositionDetail::unclaimed_exit(*code),
        )));
    };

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
    if classification.disposition() != giwri_domain::Disposition::Resolved {
        return Ok(unclassified(classification));
    }
    Ok(OutcomeSetClassification {
        outcomes: Some(selected),
        selection: Some(contract.evidence(*code)),
        resolved_slots: observations
            .iter()
            .filter_map(SlotObservation::candidate)
            .cloned()
            .collect(),
        classification,
    })
}
