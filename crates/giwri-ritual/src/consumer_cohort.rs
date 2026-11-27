//! Cohort analysis inputs derived from authored static group members.

use crate::{CohortAnalysis, MemberResult, ResultAlphabets, analyze_cohort_outcomes};
use giwri_grammar::{
    AmbiguousRetry, BoundarySummon, CohortOutcome, ConsumerRitual, ConsumerSummon, CriterionAtom,
    FailFast, GateSelector, InputDelivery, Name, containment,
};
use std::collections::{BTreeMap, BTreeSet};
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
    /// A criterion names a label no member declares as an outcome.
    UnproducibleLabel(Name),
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
            Self::UnproducibleLabel(label) => write!(
                f,
                "no member declares the outcome '{label}' a criterion counts"
            ),
        }
    }
}
impl std::error::Error for ConsumerCohortError {}

/// Largest population one expansion site may have under schema 0.6.
///
/// Count outcomes are checked for every population from empty to this size,
/// and the work ceiling multiplies a template by it. A site's collection
/// declares no bound of its own.
pub const MAX_EXPANSION_POPULATION: u64 = 1_000;

/// Every size an expansion's population can have.
pub(crate) const EXPANSION_POPULATIONS: std::ops::RangeInclusive<u64> =
    0..=MAX_EXPANSION_POPULATION;

/// Every size a static membership can have: its own.
pub(crate) fn static_population(members: usize) -> std::ops::RangeInclusive<u64> {
    let size = u64::try_from(members).expect("membership fits in u64");
    size..=size
}

/// Analyze a static group's outcomes using the union of its members' possible results.
///
/// # Errors
///
/// Refuses unknown members, dynamic populations, invalid stopped outcomes, and
/// fail-fast members that cannot be fenced safely.
///
/// # Panics
///
/// Panics if a platform can hold more than `u64::MAX` group members.
pub fn analyze_static_cohort(
    ritual: &ConsumerRitual,
    alphabets: &ResultAlphabets,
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
        alphabet.extend(member_alphabet(alphabets, member)?);
    }
    Ok(analyze_cohort_outcomes(
        &group.outcomes,
        static_population(group.members.len()),
        &alphabet,
        group.fail_fast.as_ref(),
    ))
}

/// Analyze count outcomes over every population a template can have.
///
/// # Errors
///
/// Refuses a template with no derived results.
pub fn analyze_dynamic_cohort(
    alphabets: &ResultAlphabets,
    template: &Name,
    outcomes: &BTreeMap<Name, CohortOutcome>,
    fail_fast: Option<&FailFast>,
) -> Result<CohortAnalysis, ConsumerCohortError> {
    Ok(analyze_cohort_outcomes(
        outcomes,
        EXPANSION_POPULATIONS,
        &member_alphabet(alphabets, template)?,
        fail_fast,
    ))
}

/// What one member can contribute, as sets of simultaneous labels.
///
/// `cancelled` is absent: it follows only a stop, and a fired stop takes
/// precedence over every count form.
pub(crate) fn member_alphabet(
    alphabets: &ResultAlphabets,
    member: &Name,
) -> Result<BTreeSet<MemberResult>, ConsumerCohortError> {
    let results = alphabets
        .derived
        .get(member)
        .ok_or_else(|| ConsumerCohortError::UnknownMember(member.clone()))?;
    Ok(results
        .iter()
        .map(crate::NodeResult::member_labels)
        .collect())
}

/// Analyze a group, static or over one expansion site.
pub(crate) fn analyze_group(
    ritual: &ConsumerRitual,
    alphabets: &ResultAlphabets,
    group: &Name,
) -> Result<CohortAnalysis, ConsumerCohortError> {
    let declared = ritual
        .groups
        .get(group)
        .ok_or_else(|| ConsumerCohortError::UnknownGroup(group.clone()))?;
    match declared
        .members
        .iter()
        .find_map(|member| ritual.expansions.get(member))
    {
        Some(site) => analyze_dynamic_cohort(
            alphabets,
            &site.template,
            &declared.outcomes,
            declared.fail_fast.as_ref(),
        ),
        None => analyze_static_cohort(ritual, alphabets, group),
    }
}

/// The first label a criterion counts that none of `members` declares.
pub(crate) fn unproducible_label<'a>(
    ritual: &ConsumerRitual,
    members: impl IntoIterator<Item = &'a Name>,
    outcomes: &BTreeMap<Name, CohortOutcome>,
    fail_fast: Option<&FailFast>,
) -> Option<Name> {
    let declared: BTreeSet<&Name> = members
        .into_iter()
        .filter_map(|member| ritual.summons.get(member))
        .flat_map(|summon| summon.control.outcomes.iter().flat_map(BTreeMap::keys))
        .collect();
    outcomes
        .values()
        .filter_map(CohortOutcome::criterion)
        .chain(fail_fast.map(|rule| &rule.stop_on))
        .flatten()
        .find_map(|atom| match atom {
            CriterionAtom::Label(label) if !declared.contains(label) => Some(label.clone()),
            _ => None,
        })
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
