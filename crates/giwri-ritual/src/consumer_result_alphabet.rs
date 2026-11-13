//! Staged result alphabets for the exit-selector command-Summon subset.

use giwri_domain::{DetailCode, Disposition};
use giwri_grammar::{
    AdmissionAtom, AdmissionPredicate, AdmissionValueSource, ConsumerInputSource, ConsumerRitual,
    ConsumerSummon, GateOutcome, GateSelector, Name,
};
use std::collections::BTreeSet;

/// Context needed to exclude nodes whose results use another contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummonResultContext {
    Ordinary,
    CohortMember,
    ExpansionTemplate,
}

/// One result in the scoped alphabet-independent overapproximation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AlphabetIndependentSummonResult {
    pub disposition: Disposition,
    pub outcome: Option<Name>,
    pub detail: Option<DetailCode>,
    pub slots: BTreeSet<Name>,
}

/// One exact resolved outcome selected by a Summon's exit gate.
///
/// This describes the selector's claimed exit codes and required slot set. It
/// is only the resolved subset of the full result alphabet; it says nothing
/// about whether the command will produce those slots or which failure result
/// occurs otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedExitOutcome {
    pub name: Name,
    pub exit_codes: BTreeSet<i32>,
    pub slots: BTreeSet<Name>,
}

/// One result in the staged disposition-level abstraction. Resolved entries
/// retain their exact declared outcome and required slots; failure entries
/// carry only a disposition and no slots, detail, or retained-evidence facts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DerivedExitResult {
    pub disposition: Disposition,
    pub outcome: Option<Name>,
    pub slots: BTreeSet<Name>,
}

/// Predicate/input features that the disposition-level compiler cannot
/// classify for this producer. Callers must scan the entire relevant Ritual
/// and explicitly set all four findings before compiling; there is no
/// default because an unperformed scan must not imply absence.
#[allow(
    clippy::struct_excessive_bools,
    reason = "these are four independent scan findings, each of which must be supplied explicitly"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitResultPredicateRequirements {
    pub detail_specific: bool,
    pub physical_attempt: bool,
    pub retained_evidence: bool,
    pub value_specific: bool,
}

/// An input or authored form outside this compiler's supported subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitResultAlphabetError {
    CohortMemberUnsupported,
    ExpansionTemplateUnsupported,
    BoundarySummonUnsupported,
    MissingExitGate,
    ValueSelectorsUnsupported,
    UnsupportedDetailCode(DetailCode),
    DetailPredicatesUnsupported,
    AttemptPredicatesUnsupported,
    RetainedEvidenceUnsupported,
    ValuePredicatesUnsupported,
    InvalidGate(crate::ConsumerGateError),
}

/// The requested producer cannot be scanned for the supported exit subset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitResultRequirementScanError {
    UnknownProducer(Name),
    UnsupportedProducer(Name),
}

/// Derive unsupported predicate/read requirements from a complete typed
/// Ritual for one ordinary exit-gated command producer.
///
/// The scan visits every Summon's `when` and `again`, including nested `all`
/// and `any`, but sets detail/attempt flags only for atoms naming `producer`.
/// Producer-specific semantic value atoms are flagged when their source is a
/// slot, disposition, state, or iteration value keyed by `producer`. It also
/// scans every typed Summon input for `evidence-from` reads from that
/// producer. `ConsumerStdin` contains only semantic value paths, and its
/// authored parser rejects evidence sources, so stdin cannot currently carry
/// a retained-evidence read in this type model.
///
/// This derives only these four requirements. Other semantic value atoms are
/// preserved by the typed Ritual but are outside this disposition-level
/// helper's classification; the helper makes no claim about their value
/// semantics. Active validation does not call this helper.
///
/// # Errors
///
/// Returns `UnknownProducer` if the name is not a Summon, or
/// `UnsupportedProducer` if it is an expansion site, cohort member, template,
/// or is otherwise outside the ordinary exit-gate subset. Membership is
/// derived from `ritual.groups` and `ritual.expansions`, not supplied by the
/// caller.
pub fn derive_exit_result_predicate_requirements(
    ritual: &ConsumerRitual,
    producer: &Name,
) -> Result<ExitResultPredicateRequirements, ExitResultRequirementScanError> {
    let Some(summon) = ritual.summons.get(producer) else {
        return Err(ExitResultRequirementScanError::UnknownProducer(
            producer.clone(),
        ));
    };
    let context = if ritual
        .expansions
        .values()
        .any(|site| &site.template == producer)
    {
        SummonResultContext::ExpansionTemplate
    } else if ritual
        .groups
        .values()
        .any(|group| group.members.contains(producer))
    {
        SummonResultContext::CohortMember
    } else if ritual.expansions.contains_key(producer) {
        return Err(ExitResultRequirementScanError::UnsupportedProducer(
            producer.clone(),
        ));
    } else {
        SummonResultContext::Ordinary
    };
    if validated_exit_outcomes(summon, context).is_err() {
        return Err(ExitResultRequirementScanError::UnsupportedProducer(
            producer.clone(),
        ));
    }
    let mut requirements = ExitResultPredicateRequirements {
        detail_specific: false,
        physical_attempt: false,
        retained_evidence: false,
        value_specific: false,
    };
    for consumer in ritual.summons.values() {
        for predicate in [
            consumer.control.when.as_ref(),
            consumer.control.again.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            scan_predicate_requirements(predicate, producer, &mut requirements);
        }
        requirements.retained_evidence |= consumer.control.inputs.iter().any(|input| {
            matches!(
                &input.source,
                ConsumerInputSource::Evidence(reference) if &reference.producer == producer
            )
        });
    }
    Ok(requirements)
}

fn scan_predicate_requirements(
    predicate: &AdmissionPredicate,
    producer: &Name,
    requirements: &mut ExitResultPredicateRequirements,
) {
    match predicate {
        AdmissionPredicate::Atom(AdmissionAtom::Disposition {
            producer: atom_producer,
            detail,
            attempt,
            ..
        }) if atom_producer == producer => {
            requirements.detail_specific |= detail.is_some();
            requirements.physical_attempt |= attempt.is_some();
        }
        AdmissionPredicate::Atom(AdmissionAtom::Value { path, .. }) => {
            requirements.value_specific |= match &path.source {
                AdmissionValueSource::Slot(reference) => &reference.producer == producer,
                AdmissionValueSource::Disposition(source) => source == producer,
                AdmissionValueSource::State { entry, .. }
                | AdmissionValueSource::Iteration { entry, .. } => entry == producer,
                AdmissionValueSource::Invocation(_)
                | AdmissionValueSource::ProjectCapture
                | AdmissionValueSource::ExpansionItem => false,
            };
        }
        AdmissionPredicate::All(children) | AdmissionPredicate::Any(children) => {
            for child in children {
                scan_predicate_requirements(child, producer, requirements);
            }
        }
        AdmissionPredicate::Atom(_) => {}
    }
}

fn validated_exit_outcomes(
    summon: &ConsumerSummon,
    context: SummonResultContext,
) -> Result<&std::collections::BTreeMap<Name, GateOutcome>, ExitResultAlphabetError> {
    match context {
        SummonResultContext::Ordinary => {}
        SummonResultContext::CohortMember => {
            return Err(ExitResultAlphabetError::CohortMemberUnsupported);
        }
        SummonResultContext::ExpansionTemplate => {
            return Err(ExitResultAlphabetError::ExpansionTemplateUnsupported);
        }
    }
    if summon.boundary.is_some() {
        return Err(ExitResultAlphabetError::BoundarySummonUnsupported);
    }
    let Some(outcomes) = &summon.control.outcomes else {
        return Err(ExitResultAlphabetError::MissingExitGate);
    };
    if outcomes
        .values()
        .any(|outcome| matches!(outcome.selector, GateSelector::Value { .. }))
    {
        return Err(ExitResultAlphabetError::ValueSelectorsUnsupported);
    }
    crate::validate_consumer_gate(summon).map_err(ExitResultAlphabetError::InvalidGate)?;
    Ok(outcomes)
}

/// Compile the exact resolved-outcome subset determined by an ordinary
/// command Summon's mutually exclusive exit selectors and slot contracts.
///
/// Each returned item names the exact declared exit-code set, plus every slot
/// listed under no outcome and the slots listed for this outcome (§4.2). This
/// is not a complete result alphabet: required-slot failures, unclaimed exits,
/// process failures, and input conflicts are not returned. It does not claim
/// the command can actually produce the required slots.
///
/// The caller must identify whether the Summon is ordinary, a cohort member,
/// or an expansion template from the complete Ritual. The compiler is staged
/// and is not wired into active validation.
///
/// # Errors
///
/// Refuses cohort members, expansion templates, boundaries, missing gates,
/// value selectors, and invalid exit gates.
// clone-accepted: resolved outcome projections and failure-inclusive alphabet compilation share slot partitioning but expose different completeness and refusal contracts.
pub fn compile_resolved_exit_outcomes(
    summon: &ConsumerSummon,
    context: SummonResultContext,
) -> Result<Vec<ResolvedExitOutcome>, ExitResultAlphabetError> {
    let outcomes = validated_exit_outcomes(summon, context)?;
    let outcome_slots: BTreeSet<Name> = outcomes
        .values()
        .flat_map(|outcome| outcome.slots.iter().flatten().cloned())
        .collect();
    let shared_slots: BTreeSet<Name> = summon
        .slots
        .keys()
        .filter(|slot| !outcome_slots.contains(*slot))
        .cloned()
        .collect();
    outcomes
        .iter()
        .map(|(name, outcome)| {
            let GateSelector::Exit(exit_codes) = &outcome.selector else {
                unreachable!("value gates were refused by validated_exit_outcomes")
            };
            let mut slots = shared_slots.clone();
            slots.extend(outcome.slots.iter().flatten().cloned());
            Ok(ResolvedExitOutcome {
                name: name.clone(),
                exit_codes: exit_codes.clone(),
                slots,
            })
        })
        .collect()
}

/// Compile a staged static disposition-level result alphabet for an ordinary
/// exit-gated command Summon.
///
/// The result contains exact resolved outcome/slot entries plus the possible
/// base failure classes computed from authored fields: command execution
/// failure, slot-contract failure when slots are declared, and input conflict
/// when materialized input targets overlap. It does not predict a particular
/// process attempt, attach detail codes, or model runtime artifact values.
/// Before calling, callers must scan the entire relevant Ritual for
/// detail-specific predicates, physical-attempt predicates, producer-specific
/// value predicates, and retained-evidence reads for this producer, then
/// explicitly pass all four findings. Any such use makes this abstraction
/// insufficient and is refused explicitly.
///
/// This helper is staged and is not wired into active validation.
///
/// # Errors
///
/// Refuses unsupported Summon contexts and gate shapes, detail-specific or
/// physical-attempt predicates, retained-evidence reads, producer-specific
/// value predicates, and invalid exit gates.
pub fn compile_exit_disposition_results(
    summon: &ConsumerSummon,
    context: SummonResultContext,
    predicate_requirements: ExitResultPredicateRequirements,
) -> Result<Vec<DerivedExitResult>, ExitResultAlphabetError> {
    if predicate_requirements.detail_specific {
        return Err(ExitResultAlphabetError::DetailPredicatesUnsupported);
    }
    if predicate_requirements.physical_attempt {
        return Err(ExitResultAlphabetError::AttemptPredicatesUnsupported);
    }
    if predicate_requirements.retained_evidence {
        return Err(ExitResultAlphabetError::RetainedEvidenceUnsupported);
    }
    if predicate_requirements.value_specific {
        return Err(ExitResultAlphabetError::ValuePredicatesUnsupported);
    }
    let resolved = compile_resolved_exit_outcomes(summon, context)?;
    let mut results: BTreeSet<_> = resolved
        .into_iter()
        .map(|result| DerivedExitResult {
            disposition: Disposition::Resolved,
            outcome: Some(result.name),
            slots: result.slots,
        })
        .collect();
    results.extend(
        crate::consumer_cohort::command_failure_dispositions(summon)
            .into_iter()
            .map(|disposition| DerivedExitResult {
                disposition,
                outcome: None,
                slots: BTreeSet::new(),
            }),
    );
    Ok(results.into_iter().collect())
}

/// Compile an alphabet-independent result overapproximation for an ordinary
/// command Summon whose gate uses only exit selectors.
///
/// Resolved outcomes carry all slots listed under no outcome, plus the slots
/// listed for that outcome (§4.2). An unclaimed exit contributes an
/// `execution_failed/unclaimed_exit` result. Generic `execution_failed`,
/// `input_conflicted`, and `contract_failed` results match the spike's
/// alphabet-independent failure set even where this individual command
/// cannot produce each one. `relevant_details` must include the detail
/// selectors tested for this producer. Only `unclaimed_exit` and slot
/// contract failures are supported here; the latter require a declared slot.
/// This output is
/// not an exact feasibility alphabet and must not be used for exact coverage
/// or reachability claims.
///
/// The caller must establish `context` from the complete Ritual, and supply
/// the exact referenced detail codes from relevant predicates. Details outside
/// the supported exit/slot-contract cases are refused rather than guessed.
/// This compiler does not process value selectors, boundaries, cohorts, expansion
/// templates, physical exit evidence values, or value-gate result alphabets.
/// It is staged and is not wired into active validation.
///
/// # Errors
///
/// Refuses cohort members, expansion templates, boundary Summons, missing or
/// value-selected gates, and invalid exit gates.
// clone-accepted: the independent-result compiler repeats slot partitioning to keep failure alphabet reasoning distinct from resolved-only outcome enumeration.
pub fn compile_exit_alphabet_independent_results(
    summon: &ConsumerSummon,
    context: SummonResultContext,
    relevant_details: &BTreeSet<DetailCode>,
) -> Result<Vec<AlphabetIndependentSummonResult>, ExitResultAlphabetError> {
    let outcomes = validated_exit_outcomes(summon, context)?;

    for detail in relevant_details {
        let supported = match detail {
            DetailCode::UnclaimedExit => true,
            DetailCode::SlotMissing
            | DetailCode::SlotKindMismatch
            | DetailCode::SlotAdapterFailed => !summon.slots.is_empty(),
            _ => false,
        };
        if !supported {
            return Err(ExitResultAlphabetError::UnsupportedDetailCode(*detail));
        }
    }

    let outcome_slots: BTreeSet<Name> = outcomes
        .values()
        .flat_map(|outcome| outcome.slots.iter().flatten().cloned())
        .collect();
    let shared_slots: BTreeSet<Name> = summon
        .slots
        .keys()
        .filter(|slot| !outcome_slots.contains(*slot))
        .cloned()
        .collect();
    let mut results = BTreeSet::new();
    for (name, outcome) in outcomes {
        let GateSelector::Exit(_) = &outcome.selector else {
            unreachable!("value gates were refused above")
        };
        let mut slots = shared_slots.clone();
        slots.extend(outcome.slots.iter().flatten().cloned());
        results.insert(AlphabetIndependentSummonResult {
            disposition: Disposition::Resolved,
            outcome: Some(name.clone()),
            detail: None,
            slots,
        });
    }
    for disposition in [
        Disposition::ExecutionFailed,
        Disposition::InputConflicted,
        Disposition::ContractFailed,
    ] {
        results.insert(AlphabetIndependentSummonResult {
            disposition,
            outcome: None,
            detail: None,
            slots: BTreeSet::new(),
        });
    }
    results.insert(AlphabetIndependentSummonResult {
        disposition: Disposition::ExecutionFailed,
        outcome: None,
        detail: Some(DetailCode::UnclaimedExit),
        slots: BTreeSet::new(),
    });
    for detail in relevant_details {
        if *detail == DetailCode::UnclaimedExit {
            continue;
        }
        results.insert(AlphabetIndependentSummonResult {
            disposition: Disposition::ContractFailed,
            outcome: None,
            detail: Some(*detail),
            slots: BTreeSet::new(),
        });
    }
    Ok(results.into_iter().collect())
}
