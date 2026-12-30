//! The finite result alphabet of each graph node, for reachable-state analysis.
//!
//! An alphabet lists every result class an admission test can tell apart. A
//! missing class would make the analysis accept a Ritual it has not examined,
//! so each class list over-approximates: distinct failure details and physical
//! outcomes are combined freely, and JSON values are represented by one value
//! for every way the Ritual's comparisons can split them.

use crate::consumer_cohort::command_failure_dispositions;
use crate::{AdmissionCondition, normalize_authored_admission};
use giwri_domain::{
    CanonicalJson, DetailCode, Disposition, PreLaunchReason, SecretUnavailable, SetupStage,
    SetupStep, UnavailableReason,
};
use giwri_grammar::{
    AdmissionValueSource, AttemptTest, BoundarySummon, ConsumerGather, ConsumerRitual,
    ConsumerSummon, DetailEvidence, DetailTest, GateSelector, JsonShape, Name, PublishDestination,
    ValueComparison,
};
use std::collections::{BTreeMap, BTreeSet};

/// Largest number of result classes one Summon may have.
///
/// Classes multiply across independently tested JSON fields, details, and
/// attempts. A larger alphabet is refused instead of approximated.
pub const MAX_RESULT_CLASSES: usize = 4096;

/// One way a node can settle, as far as any declared test can observe.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeResult {
    pub disposition: Disposition,
    /// The authored labels; always empty unless `disposition` is resolved.
    pub labels: BTreeSet<Name>,
    /// Slots this result resolves; always empty unless it is resolved.
    pub slots: BTreeSet<Name>,
    /// Which of the node's [`ResultAlphabets::tests`] this result satisfies.
    pub tests: BTreeSet<usize>,
}

impl NodeResult {
    fn failed(disposition: Disposition, tests: BTreeSet<usize>) -> Self {
        Self {
            disposition,
            labels: BTreeSet::new(),
            slots: BTreeSet::new(),
            tests,
        }
    }

    /// The names a cohort criterion can match on this result: its one
    /// disposition, and a resolved member's authored labels besides.
    /// Disposition spellings are reserved as outcome names, so the two never
    /// collide.
    #[must_use]
    pub fn member_labels(&self) -> BTreeSet<Name> {
        let mut names = BTreeSet::from([disposition_name(self.disposition)]);
        if self.disposition == Disposition::Resolved {
            names.extend(self.labels.iter().cloned());
        }
        names
    }
}

/// The disposition's registered spelling as a member-result name.
pub(crate) fn disposition_name(disposition: Disposition) -> Name {
    Name::new(disposition.key()).expect("every disposition key is a name")
}

/// Why a result alphabet could not be derived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultAlphabetError {
    /// The classes exceed [`MAX_RESULT_CLASSES`].
    TooManyClasses(Name),
    /// A selector or predicate compares a field without a finite description.
    UncomparableField(Name),
}

/// Every named node's result classes and the tests they are classified by.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResultAlphabets {
    /// The classes the authored surface permits.
    pub derived: BTreeMap<Name, Vec<NodeResult>>,
    /// The same resolved classes with every failure disposition added, so that
    /// computed scopes do not depend on how complete `derived` is.
    pub all_failures: BTreeMap<Name, Vec<NodeResult>>,
    /// Detail, attempt, and JSON value tests by the node they observe.
    pub tests: BTreeMap<Name, Vec<AdmissionCondition>>,
}

/// Collect the result tests that outcome and disposition alone do not decide.
///
/// The predicates must already have passed
/// [`crate::validate_consumer_predicates`], which refuses value tests whose
/// source is not a typed JSON field.
#[must_use]
pub fn result_tests(ritual: &ConsumerRitual) -> BTreeMap<Name, Vec<AdmissionCondition>> {
    let mut tests: BTreeMap<Name, Vec<AdmissionCondition>> = BTreeMap::new();
    for summon in ritual.summons.values() {
        for predicate in [&summon.control.when, &summon.control.again]
            .into_iter()
            .flatten()
        {
            // Alternatives over the limit are refused where they are compiled.
            let alternatives =
                normalize_authored_admission(predicate, MAX_RESULT_CLASSES).unwrap_or_default();
            for condition in alternatives.into_iter().flatten() {
                let producer = match &condition {
                    AdmissionCondition::Disposition {
                        producer,
                        detail,
                        attempt,
                        ..
                    } if detail.is_some() || attempt.is_some() => producer.clone(),
                    AdmissionCondition::Value { path, .. } => match &path.source {
                        AdmissionValueSource::Slot(slot) => slot.producer.clone(),
                        _ => continue,
                    },
                    _ => continue,
                };
                let known = tests.entry(producer).or_default();
                if !known.contains(&condition) {
                    known.push(condition);
                }
            }
        }
    }
    tests
}

/// Derive the result alphabet of every Summon, site, Gather, and group.
///
/// # Errors
///
/// Refuses alphabets over [`MAX_RESULT_CLASSES`] and comparisons over fields
/// that declare no scalar shape.
pub fn derive_result_alphabets(
    ritual: &ConsumerRitual,
) -> Result<ResultAlphabets, ResultAlphabetError> {
    let mut alphabets = ResultAlphabets {
        tests: result_tests(ritual),
        ..ResultAlphabets::default()
    };
    for (name, summon) in &ritual.summons {
        let tests = alphabets.tests.get(name).cloned().unwrap_or_default();
        let resolved = resolved_results(name, summon, &tests)?;
        let reports = |code| can_report(summon, code);
        let derived = with_failures(name, &reports, &resolved, possible_failures(summon), &tests)?;
        let mut every = BTreeSet::from([Disposition::ExecutionFailed, Disposition::ContractFailed]);
        every.extend(possible_failures(summon));
        let all_failures = with_failures(name, &reports, &resolved, every, &tests)?;
        alphabets.derived.insert(name.clone(), derived);
        alphabets.all_failures.insert(name.clone(), all_failures);
    }
    for name in ritual.expansions.keys() {
        let tests = alphabets.tests.get(name).cloned().unwrap_or_default();
        let results = site_results(name, &tests)?;
        alphabets.derived.insert(name.clone(), results.clone());
        alphabets.all_failures.insert(name.clone(), results);
    }
    derive_cohort_alphabets(ritual, &mut alphabets)?;
    Ok(alphabets)
}

/// Derive every group's and Gather's alphabet from its members' current
/// alphabets: its reachable outcome sets over their derived results, and
/// separately over their results with every failure.
///
/// # Errors
///
/// Refuses a cohort with more than [`MAX_RESULT_CLASSES`] outcome sets.
pub fn derive_cohort_alphabets(
    ritual: &ConsumerRitual,
    alphabets: &mut ResultAlphabets,
) -> Result<(), ResultAlphabetError> {
    let every = ResultAlphabets {
        derived: alphabets.all_failures.clone(),
        ..ResultAlphabets::default()
    };
    for (view, all) in [(alphabets.clone(), false), (every, true)] {
        let cohorts = ritual
            .gathers
            .iter()
            .map(|(name, gather)| {
                let analysis = gather.outcomes.as_ref().and_then(|outcomes| {
                    let template = &ritual.expansions.get(&gather.expansion)?.template;
                    crate::analyze_dynamic_cohort(&view, template, outcomes, None).ok()
                });
                (name, analysis, BTreeSet::from([ConsumerGather::output()]))
            })
            .chain(ritual.groups.iter().map(|(name, group)| {
                let analysis =
                    crate::consumer_cohort::analyze_group(ritual, &view, name, group).ok();
                (name, analysis, BTreeSet::new())
            }));
        for (name, analysis, slots) in cohorts {
            let results = cohort_results(name, analysis, &slots)?;
            let target = if all {
                &mut alphabets.all_failures
            } else {
                &mut alphabets.derived
            };
            target.insert(name.clone(), results);
        }
    }
    Ok(())
}

/// An expansion site resolves with a membership, or its collection has none.
fn site_results(
    name: &Name,
    tests: &[AdmissionCondition],
) -> Result<Vec<NodeResult>, ResultAlphabetError> {
    with_failures(
        name,
        &DetailCode::is_of_expansion_site,
        &BTreeSet::from([plain_resolution(BTreeSet::new())]),
        BTreeSet::from([Disposition::ContractFailed]),
        tests,
    )
}

fn plain_resolution(slots: BTreeSet<Name>) -> NodeResult {
    NodeResult {
        disposition: Disposition::Resolved,
        labels: BTreeSet::new(),
        slots,
        tests: BTreeSet::new(),
    }
}

/// A cohort resolves with one of its reachable outcome sets; a cohort with no
/// outcomes, or one validation will refuse, resolves plainly.
fn cohort_results(
    name: &Name,
    analysis: Option<crate::CohortAnalysis>,
    slots: &BTreeSet<Name>,
) -> Result<Vec<NodeResult>, ResultAlphabetError> {
    let Some(analysis) = analysis else {
        return Ok(vec![plain_resolution(slots.clone())]);
    };
    if analysis.outcome_sets.len() > MAX_RESULT_CLASSES {
        return Err(ResultAlphabetError::TooManyClasses(name.clone()));
    }
    Ok(analysis
        .outcome_sets
        .into_iter()
        .map(|labels| NodeResult {
            labels,
            ..plain_resolution(slots.clone())
        })
        .collect())
}

/// The failure dispositions a Summon of this kind can settle with.
fn possible_failures(summon: &ConsumerSummon) -> BTreeSet<Disposition> {
    match &summon.boundary {
        Some(BoundarySummon::Capture(_)) => BTreeSet::from([Disposition::ExecutionFailed]),
        Some(BoundarySummon::Publish(publish)) => {
            let mut failures =
                BTreeSet::from([Disposition::ExecutionFailed, Disposition::PublishAmbiguous]);
            if publish.destination == PublishDestination::MergeIntoRoot {
                failures.insert(Disposition::PublishConflict);
            }
            failures
        }
        None => command_failure_dispositions(summon),
    }
}

fn with_failures(
    name: &Name,
    reports: &dyn Fn(DetailCode) -> bool,
    resolved: &BTreeSet<NodeResult>,
    failures: BTreeSet<Disposition>,
    tests: &[AdmissionCondition],
) -> Result<Vec<NodeResult>, ResultAlphabetError> {
    let mut results = resolved.clone();
    for disposition in failures {
        results.extend(
            failure_classes(reports, disposition, tests)
                .into_iter()
                .map(|class| NodeResult::failed(disposition, class.satisfied(tests))),
        );
    }
    if results.len() > MAX_RESULT_CLASSES {
        return Err(ResultAlphabetError::TooManyClasses(name.clone()));
    }
    Ok(results.into_iter().collect())
}

/// Every resolved class: one per claimable exit code and JSON value pattern.
fn resolved_results(
    name: &Name,
    summon: &ConsumerSummon,
    tests: &[AdmissionCondition],
) -> Result<BTreeSet<NodeResult>, ResultAlphabetError> {
    let outcomes = summon.control.outcomes.as_ref();
    let selectors: Vec<_> = outcomes.into_iter().flatten().collect();
    // A normal zero exit always resolves; any other exit only when claimed.
    let mut exits = BTreeSet::from([0]);
    for (_, outcome) in &selectors {
        if let GateSelector::Exit(codes) = &outcome.selector {
            exits.extend(codes.iter().copied());
        }
    }
    let patterns = value_patterns(name, summon, tests)?;
    let conditional: BTreeSet<_> = selectors
        .iter()
        .flat_map(|(_, outcome)| outcome.slots.iter().flatten().cloned())
        .collect();
    let mut results = BTreeSet::new();
    for exit in exits {
        for pattern in &patterns {
            let mut labels = BTreeSet::new();
            let mut slots: BTreeSet<Name> = summon
                .slots
                .keys()
                .filter(|slot| !conditional.contains(*slot))
                .cloned()
                .collect();
            for (label, outcome) in &selectors {
                let selected = match &outcome.selector {
                    GateSelector::Exit(codes) => codes.contains(&exit),
                    GateSelector::Value { path, comparison } => {
                        pattern.holds(&path.slot, &path.fields, comparison)
                    }
                };
                if selected {
                    labels.insert((*label).clone());
                    slots.extend(outcome.slots.iter().flatten().cloned());
                }
            }
            let satisfied = tests
                .iter()
                .enumerate()
                .filter(|(_, test)| match test {
                    AdmissionCondition::Value { path, comparison } => matches!(
                        &path.source,
                        AdmissionValueSource::Slot(slot) if slots.contains(&slot.slot)
                            && pattern.holds(&slot.slot, &path.fields, comparison)
                    ),
                    AdmissionCondition::Disposition {
                        disposition: Disposition::Resolved,
                        attempt: Some(AttemptTest::Exited(code)),
                        ..
                    } => *code == exit,
                    _ => false,
                })
                .map(|(index, _)| index)
                .collect();
            results.insert(NodeResult {
                disposition: Disposition::Resolved,
                labels,
                slots,
                tests: satisfied,
            });
        }
    }
    Ok(results)
}

/// One joint assignment of values to every field the Ritual compares.
struct ValuePattern(BTreeMap<(Name, Vec<Name>), CanonicalJson>);

impl ValuePattern {
    fn holds(&self, slot: &Name, fields: &[Name], comparison: &ValueComparison) -> bool {
        self.0
            .get(&(slot.clone(), fields.to_vec()))
            .is_some_and(|value| comparison.accepts(value))
    }
}

fn value_patterns(
    name: &Name,
    summon: &ConsumerSummon,
    tests: &[AdmissionCondition],
) -> Result<Vec<ValuePattern>, ResultAlphabetError> {
    let mut comparisons: BTreeMap<(Name, Vec<Name>), Vec<&ValueComparison>> = BTreeMap::new();
    for outcome in summon.control.outcomes.iter().flat_map(BTreeMap::values) {
        if let GateSelector::Value { path, comparison } = &outcome.selector {
            comparisons
                .entry((path.slot.clone(), path.fields.clone()))
                .or_default()
                .push(comparison);
        }
    }
    for test in tests {
        if let AdmissionCondition::Value { path, comparison } = test
            && let AdmissionValueSource::Slot(slot) = &path.source
        {
            comparisons
                .entry((slot.slot.clone(), path.fields.clone()))
                .or_default()
                .push(comparison);
        }
    }
    let mut patterns = vec![BTreeMap::new()];
    for (field, comparisons) in comparisons {
        let shape = summon
            .slots
            .get(&field.0)
            .and_then(|slot| slot.shape.as_ref())
            .and_then(|shape| shape.field(&field.1))
            .ok_or_else(|| ResultAlphabetError::UncomparableField(name.clone()))?;
        // One representative per distinguishable truth assignment.
        let mut representatives: BTreeMap<Vec<bool>, CanonicalJson> = BTreeMap::new();
        for value in candidate_values(shape, &comparisons)
            .ok_or_else(|| ResultAlphabetError::UncomparableField(name.clone()))?
        {
            let truth = comparisons
                .iter()
                .map(|comparison| comparison.accepts(&value))
                .collect();
            representatives.entry(truth).or_insert(value);
        }
        if patterns.len() * representatives.len() > MAX_RESULT_CLASSES {
            return Err(ResultAlphabetError::TooManyClasses(name.clone()));
        }
        let mut next = Vec::with_capacity(patterns.len() * representatives.len());
        for pattern in &patterns {
            for value in representatives.values() {
                let mut pattern: BTreeMap<_, _> = pattern.clone();
                pattern.insert(field.clone(), value.clone());
                next.push(pattern);
            }
        }
        patterns = next;
    }
    Ok(patterns.into_iter().map(ValuePattern).collect())
}

/// Values covering every region the comparisons divide the shape into, or
/// `None` when the shape is not a scalar.
fn candidate_values(
    shape: &JsonShape,
    comparisons: &[&ValueComparison],
) -> Option<Vec<CanonicalJson>> {
    let constants = || {
        comparisons
            .iter()
            .flat_map(|comparison| match comparison {
                ValueComparison::Eq(value) => vec![value.clone()],
                ValueComparison::In(values) => values.clone(),
                ValueComparison::Lt(_)
                | ValueComparison::Le(_)
                | ValueComparison::Gt(_)
                | ValueComparison::Ge(_) => Vec::new(),
            })
            .collect::<Vec<_>>()
    };
    match shape {
        JsonShape::Boolean => Some(vec![
            CanonicalJson::boolean(false),
            CanonicalJson::boolean(true),
        ]),
        JsonShape::Enum { values } => Some(
            values
                .iter()
                .map(|value| CanonicalJson::string(value.as_str()))
                .collect(),
        ),
        JsonShape::String { .. } => {
            // Constants plus one text no constant can equal. The shape bounds
            // length, so that text need not be deliverable: it only adds the
            // class in which no comparison holds.
            let mut values = constants();
            let longest = values
                .iter()
                .filter_map(CanonicalJson::text)
                .map(str::len)
                .max()
                .unwrap_or(0);
            values.push(CanonicalJson::string("x".repeat(longest + 1)));
            Some(values)
        }
        JsonShape::Integer { min, max } => {
            let mut points: BTreeSet<i64> = constants()
                .iter()
                .filter_map(CanonicalJson::integral)
                .collect();
            points.extend(
                comparisons
                    .iter()
                    .filter_map(|comparison| match comparison {
                        ValueComparison::Lt(value)
                        | ValueComparison::Le(value)
                        | ValueComparison::Gt(value)
                        | ValueComparison::Ge(value) => Some(*value),
                        ValueComparison::Eq(_) | ValueComparison::In(_) => None,
                    }),
            );
            let around: BTreeSet<i64> = points
                .iter()
                .flat_map(|point| [point.saturating_sub(1), *point, point.saturating_add(1)])
                .chain([*min, *max])
                .filter(|point| (min..=max).contains(&point))
                .collect();
            Some(
                around
                    .into_iter()
                    .filter_map(|point| CanonicalJson::exact_integer(point).ok())
                    .collect(),
            )
        }
        JsonShape::Any | JsonShape::Object { .. } => None,
    }
}

/// One failure as far as detail and attempt tests can tell.
struct FailureClass {
    disposition: Disposition,
    detail: Option<(DetailCode, Option<DetailEvidence>)>,
    attempt: AttemptClass,
}

#[derive(Clone, PartialEq, Eq)]
enum AttemptClass {
    /// A physical outcome no test names.
    Unnamed,
    Named(AttemptTest),
    NeverLaunched(PreLaunchReason),
}

impl FailureClass {
    fn satisfied(&self, tests: &[AdmissionCondition]) -> BTreeSet<usize> {
        tests
            .iter()
            .enumerate()
            .filter(|(_, test)| match test {
                AdmissionCondition::Disposition {
                    disposition,
                    detail,
                    attempt,
                    ..
                } => {
                    *disposition == self.disposition
                        && detail.as_ref().is_none_or(|detail| self.has_detail(detail))
                        && attempt.is_none_or(|attempt| self.has_attempt(attempt))
                }
                _ => false,
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn has_detail(&self, expected: &DetailTest) -> bool {
        self.detail.as_ref().is_some_and(|(code, evidence)| {
            *code == expected.code
                && (expected.evidence.is_none() || *evidence == expected.evidence)
        })
    }

    fn has_attempt(&self, expected: AttemptTest) -> bool {
        match (&self.attempt, expected) {
            (AttemptClass::Named(actual), expected) => *actual == expected,
            (AttemptClass::NeverLaunched(reason), AttemptTest::NeverLaunched(expected)) => {
                expected.matches(*reason)
            }
            (AttemptClass::Unnamed | AttemptClass::NeverLaunched(_), _) => false,
        }
    }
}

/// Whether a Summon can settle with this detail at all. Anything not known to
/// be impossible counts as possible.
fn can_report(summon: &ConsumerSummon, code: DetailCode) -> bool {
    match code {
        DetailCode::SlotMissing | DetailCode::SlotKindMismatch | DetailCode::SlotAdapterFailed => {
            !summon.slots.is_empty()
        }
        // An exit gate with no matching label resolves with none.
        DetailCode::OutcomeUnmatched => summon
            .control
            .outcomes
            .iter()
            .flat_map(BTreeMap::values)
            .any(|outcome| matches!(outcome.selector, GateSelector::Value { .. })),
        // Only an expansion site decides a membership.
        code if code.is_of_expansion_site() => false,
        // `group_stop` is spelled only with `cancelled`, which is never a
        // member's own failure class, so it is never asked about here.
        _ => true,
    }
}

/// Every combination of a named or unnamed detail and physical outcome.
///
/// Some combinations cannot occur together. Keeping them only makes the
/// analysis refuse more.
fn failure_classes(
    reports: &dyn Fn(DetailCode) -> bool,
    disposition: Disposition,
    tests: &[AdmissionCondition],
) -> Vec<FailureClass> {
    let mut details = vec![None];
    let mut attempts = vec![AttemptClass::Unnamed];
    for test in tests {
        let AdmissionCondition::Disposition {
            disposition: tested,
            detail,
            attempt,
            ..
        } = test
        else {
            continue;
        };
        if *tested != disposition {
            continue;
        }
        if let Some(detail) = detail
            && reports(detail.code)
        {
            for evidence in [None, detail.evidence.clone()] {
                let class = Some((detail.code, evidence));
                if !details.contains(&class) {
                    details.push(class);
                }
            }
        }
        match attempt {
            Some(AttemptTest::NeverLaunched(_)) => {
                if !attempts
                    .iter()
                    .any(|class| matches!(class, AttemptClass::NeverLaunched(_)))
                {
                    attempts.extend(pre_launch_reasons().map(AttemptClass::NeverLaunched));
                }
            }
            Some(attempt) => {
                let class = AttemptClass::Named(*attempt);
                if !attempts.contains(&class) {
                    attempts.push(class);
                }
            }
            None => {}
        }
    }
    details
        .iter()
        .flat_map(|detail| {
            attempts.iter().map(|attempt| FailureClass {
                disposition,
                detail: detail.clone(),
                attempt: attempt.clone(),
            })
        })
        .collect()
}

/// Every registered reason a process was never launched.
fn pre_launch_reasons() -> impl Iterator<Item = PreLaunchReason> {
    let unavailable = UnavailableReason::ALL
        .into_iter()
        .map(PreLaunchReason::SandboxUnavailable);
    let setup = SetupStage::ALL.into_iter().flat_map(|stage| {
        SetupStep::ALL
            .into_iter()
            .map(move |step| PreLaunchReason::SandboxSetupFailed { stage, step })
    });
    let secret = SecretUnavailable::ALL
        .into_iter()
        .map(PreLaunchReason::SecretUnavailable);
    [
        PreLaunchReason::SandboxRefused,
        PreLaunchReason::SandboxSpawnFailed,
        PreLaunchReason::CaptureUnenforceable,
    ]
    .into_iter()
    .chain(unavailable)
    .chain(setup)
    .chain(secret)
}
