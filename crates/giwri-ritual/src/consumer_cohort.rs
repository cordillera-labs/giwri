//! Cohort analysis inputs derived from authored static group members.

use crate::{CohortAnalysis, analyze_cohort_outcomes};
use giwri_grammar::{
    AmbiguousRetry, BoundarySummon, CohortOutcome, ConsumerRitual, ConsumerSummon, GateSelector,
    InputDelivery, Name, containment,
};
use std::collections::BTreeSet;
use std::fmt;

/// Why an authored group cannot yet be analyzed as a static cohort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerCohortError {
    UnknownGroup(Name),
    UnknownMember(Name),
    ExpansionMember(Name),
    TemplateMember(Name),
    StoppedWithoutFailFast(Name),
    UnsafeMember(Name),
    EffectfulMember(Name),
    MissingRuntime(Name),
}

impl fmt::Display for ConsumerCohortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownGroup(name) => write!(f, "unknown group '{name}'"),
            Self::UnknownMember(name) => write!(f, "unknown group member '{name}'"),
            Self::ExpansionMember(name) => {
                write!(f, "expansion '{name}' requires a population range")
            }
            Self::TemplateMember(name) => write!(
                f,
                "template '{name}' must be grouped through its expansion site"
            ),
            Self::StoppedWithoutFailFast(name) => {
                write!(f, "group '{name}' declares stopped without fail-fast")
            }
            Self::UnsafeMember(name) => {
                write!(f, "fail-fast member '{name}' declares unsafe retry")
            }
            Self::EffectfulMember(name) => {
                write!(f, "fail-fast member '{name}' has external-effect authority")
            }
            Self::MissingRuntime(name) => {
                write!(f, "fail-fast member '{name}' has no resolved Runtime")
            }
        }
    }
}
impl std::error::Error for ConsumerCohortError {}

/// Analyze a static group's outcomes using the union of its members' possible results.
///
/// # Errors
///
/// Refuses unknown members, dynamic populations, invalid stopped outcomes, and
/// fail-fast members that cannot be fenced safely. A dynamic group's size is
/// determined by the future expansion population and must be analyzed separately.
///
/// # Panics
///
/// Panics if a platform can hold more than `u64::MAX` group members.
pub fn analyze_static_cohort(
    ritual: &ConsumerRitual,
    group_name: &Name,
) -> Result<CohortAnalysis, ConsumerCohortError> {
    let group = ritual
        .groups
        .get(group_name)
        .ok_or_else(|| ConsumerCohortError::UnknownGroup(group_name.clone()))?;
    if group.fail_fast.is_none()
        && group
            .outcomes
            .values()
            .any(|rule| matches!(rule, CohortOutcome::Stopped))
    {
        return Err(ConsumerCohortError::StoppedWithoutFailFast(
            group_name.clone(),
        ));
    }
    let mut alphabet = BTreeSet::new();
    for member in &group.members {
        if ritual
            .expansions
            .values()
            .any(|site| &site.template == member)
        {
            return Err(ConsumerCohortError::TemplateMember(member.clone()));
        }
        if ritual.expansions.contains_key(member) {
            return Err(ConsumerCohortError::ExpansionMember(member.clone()));
        }
        let summon = ritual
            .summons
            .get(member)
            .ok_or_else(|| ConsumerCohortError::UnknownMember(member.clone()))?;
        if group.fail_fast.is_some() {
            validate_fenceable(ritual, member, summon)?;
        }
        alphabet.extend(member_alphabet(summon, group.fail_fast.is_some()));
    }
    let size = u64::try_from(group.members.len()).expect("membership fits in u64");
    Ok(analyze_cohort_outcomes(
        &group.outcomes,
        size..=size,
        &alphabet,
        group.fail_fast.as_ref(),
    ))
}

pub(crate) fn validate_fenceable(
    ritual: &ConsumerRitual,
    member: &Name,
    summon: &ConsumerSummon,
) -> Result<(), ConsumerCohortError> {
    if summon.ambiguous_retry == Some(AmbiguousRetry::Unsafe) {
        return Err(ConsumerCohortError::UnsafeMember(member.clone()));
    }
    if matches!(summon.boundary, Some(BoundarySummon::Publish(_))) {
        return Err(ConsumerCohortError::EffectfulMember(member.clone()));
    }
    if summon.boundary.is_none() {
        let runtime = summon
            .runtime
            .as_ref()
            .or(ritual.default_runtime.as_ref())
            .and_then(|name| ritual.runtimes.get(name))
            .ok_or_else(|| ConsumerCohortError::MissingRuntime(member.clone()))?;
        if runtime.grants_external_effect() {
            return Err(ConsumerCohortError::EffectfulMember(member.clone()));
        }
    }
    Ok(())
}

pub(crate) fn member_alphabet(summon: &ConsumerSummon, can_cancel: bool) -> BTreeSet<Name> {
    let mut results = BTreeSet::new();
    match &summon.boundary {
        Some(BoundarySummon::Capture(_)) => {
            add_member_result(&mut results, "execution_failed");
            add_member_result(&mut results, "resolved");
        }
        Some(BoundarySummon::Publish(_)) => {
            add_member_result(&mut results, "execution_failed");
            add_member_result(&mut results, "resolved");
            add_member_result(&mut results, "publish_ambiguous");
        }
        None => {
            if summon.control.outcomes.is_none() {
                add_member_result(&mut results, "resolved");
            }
            results.extend(
                command_failure_dispositions(summon)
                    .into_iter()
                    .map(|disposition| {
                        Name::new(disposition.key()).expect("fixed result is a name")
                    }),
            );
        }
    }
    if can_cancel {
        add_member_result(&mut results, "cancelled");
    }
    if let Some(outcomes) = &summon.control.outcomes {
        results.extend(outcomes.keys().cloned());
    }
    results
}

fn add_member_result(results: &mut BTreeSet<Name>, value: &str) {
    results.insert(Name::new(value).expect("fixed result is a name"));
}

/// Static disposition classes for an ordinary command Summon. These are the
/// plan's abstraction classes, not predictions about a particular process
/// attempt. Input conflicts are possible only when materialized targets
/// overlap; environment deliveries do not have view targets.
pub(crate) fn command_failure_dispositions(
    summon: &ConsumerSummon,
) -> BTreeSet<giwri_domain::Disposition> {
    use giwri_domain::Disposition;

    let mut results = BTreeSet::from([Disposition::ExecutionFailed]);
    if !summon.slots.is_empty()
        || summon.control.outcomes.as_ref().is_some_and(|outcomes| {
            outcomes
                .values()
                .any(|outcome| matches!(outcome.selector, GateSelector::Value { .. }))
        })
    {
        results.insert(Disposition::ContractFailed);
    }
    let targets: Vec<_> = summon
        .control
        .inputs
        .iter()
        .filter_map(|input| match &input.delivery {
            InputDelivery::Materialized { target, .. } => Some(target),
            InputDelivery::Environment(_) => None,
        })
        .collect();
    if targets.iter().enumerate().any(|(i, target)| {
        targets
            .iter()
            .skip(i + 1)
            .any(|other| containment(target, other).is_some())
    }) {
        results.insert(Disposition::InputConflicted);
    }
    results
}
