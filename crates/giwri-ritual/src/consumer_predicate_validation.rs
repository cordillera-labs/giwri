//! Cross-reference and value checks for consumer admission atoms.

use giwri_grammar::{
    AdmissionAtom, AdmissionPredicate, AdmissionValueSource, ConsumerRitual, Name, ReusePolicy,
    SlotKind,
};

/// The refusal of a predicate over one member of a group or expansion.
pub(crate) const NAMES_COHORT_MEMBER: &str = "a predicate cannot name an individual cohort member";

/// A `when` or `again` atom names a missing or unsuitable fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerPredicateError {
    pub consumer: Name,
    pub predicate: &'static str,
    pub reason: &'static str,
}

/// Validate admission atom references and their statically known contracts.
///
/// Reachability, alternative exclusivity, and loop scope are checked separately.
///
/// # Errors
///
/// Refuses unknown outcomes, invalid references or value comparisons, and
/// predicates on individual group or Expansion members.
pub fn validate_consumer_predicates(ritual: &ConsumerRitual) -> Result<(), ConsumerPredicateError> {
    for (name, summon) in &ritual.summons {
        for (label, predicate) in [
            ("when", summon.control.when.as_ref()),
            ("again", summon.control.again.as_ref()),
        ] {
            if let Some(predicate) = predicate {
                check_predicate(ritual, predicate).map_err(|reason| ConsumerPredicateError {
                    consumer: name.clone(),
                    predicate: label,
                    reason,
                })?;
            }
        }
        for input in &summon.control.inputs {
            if let Some(guard) = &input.when {
                // A current-occurrence guard is one exact classifier/label
                // membership test. Independent and disjunctive admission
                // predicates remain Summon-level when/again contracts.
                if !matches!(
                    guard,
                    AdmissionPredicate::Atom(AdmissionAtom::Outcome { .. })
                ) {
                    return Err(ConsumerPredicateError {
                        consumer: name.clone(),
                        predicate: "input.when",
                        reason: "conditional required input needs one classifier outcome label",
                    });
                }
                check_predicate(ritual, guard).map_err(|reason| ConsumerPredicateError {
                    consumer: name.clone(),
                    predicate: "input.when",
                    reason,
                })?;
            }
        }
    }
    Ok(())
}

fn check_predicate(
    ritual: &ConsumerRitual,
    predicate: &AdmissionPredicate,
) -> Result<(), &'static str> {
    match predicate {
        AdmissionPredicate::All(children) | AdmissionPredicate::Any(children) => {
            for child in children {
                check_predicate(ritual, child)?;
            }
        }
        AdmissionPredicate::Atom(atom) => {
            let named = match atom {
                AdmissionAtom::Outcome { producer, .. }
                | AdmissionAtom::Disposition { producer, .. } => Some(producer),
                AdmissionAtom::Value { path, .. } => match &path.source {
                    AdmissionValueSource::Slot(reference) => Some(&reference.producer),
                    AdmissionValueSource::Disposition(name)
                    | AdmissionValueSource::State { entry: name, .. }
                    | AdmissionValueSource::Iteration { entry: name, .. } => Some(name),
                    _ => None,
                },
                AdmissionAtom::Exhausted(_) => None,
            };
            if named.is_some_and(|producer| {
                ritual
                    .groups
                    .values()
                    .any(|group| group.members.contains(producer))
                    || ritual
                        .expansions
                        .values()
                        .any(|site| &site.template == producer)
            }) {
                return Err(NAMES_COHORT_MEMBER);
            }
            match atom {
                AdmissionAtom::Outcome { producer, outcome } => {
                    let found = ritual
                        .summons
                        .get(producer)
                        .and_then(|summon| summon.control.outcomes.as_ref())
                        .is_some_and(|outcomes| outcomes.contains_key(outcome))
                        || ritual
                            .groups
                            .get(producer)
                            .is_some_and(|group| group.outcomes.contains_key(outcome))
                        || ritual
                            .gathers
                            .get(producer)
                            .and_then(|gather| gather.outcomes.as_ref())
                            .is_some_and(|outcomes| outcomes.contains_key(outcome));
                    if !found {
                        return Err("unknown producer outcome");
                    }
                }
                AdmissionAtom::Disposition {
                    producer, attempt, ..
                } => {
                    let exists = ritual.summons.contains_key(producer)
                        || ritual.groups.contains_key(producer)
                        || ritual.gathers.contains_key(producer)
                        || ritual.expansions.contains_key(producer);
                    if !exists {
                        return Err("unknown disposition producer");
                    }
                    if attempt.is_some()
                        && !ritual.summons.get(producer).is_some_and(|summon| {
                            summon.boundary.is_none() && summon.reuse != Some(ReusePolicy::Exact)
                        })
                    {
                        return Err("attempt predicates require a non-reused command Summon");
                    }
                }
                AdmissionAtom::Value { path, comparison } => {
                    let contract = crate::consumer_input_validation::input_contract(ritual, path)?;
                    let comparable = match contract {
                        Some(contract) => {
                            contract.kind == SlotKind::Json
                                && contract
                                    .shape
                                    .as_ref()
                                    .is_some_and(|shape| comparison.is_compatible_with(shape))
                        }
                        // A slot with no contract is a Gather's population.
                        None => !matches!(path.source, AdmissionValueSource::Slot(_)),
                    };
                    if !comparable {
                        return Err(
                            "value comparison requires a compatible constrained JSON scalar",
                        );
                    }
                }
                AdmissionAtom::Exhausted(entry) => {
                    if ritual
                        .summons
                        .get(entry)
                        .is_none_or(|summon| summon.control.max_visits.is_none())
                    {
                        return Err("exhausted names no loop entry");
                    }
                }
            }
        }
    }
    Ok(())
}
