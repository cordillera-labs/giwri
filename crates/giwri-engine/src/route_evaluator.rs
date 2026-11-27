//! Pure evaluation of the unordered predicates in one route declaration.
//!
//! Callers provide only the immutable facts named by the predicate vocabulary:
//! the source disposition, optional terminal detail classification, successful
//! own JSON output, an optional validated durable Waking result for attempt
//! tests, and exact semantic values keyed by their typed source. This module
//! performs no lookup, I/O, or scheduling. Missing required values and values
//! that violate the scalar contract are errors, not predicate nonmatches.

use crate::{
    CanonicalRouteRuleIdentity, RouteDecisionMatch, TerminalClassification, TerminalEvidence,
    WakingResultRoutingFacts,
};
use giwri_domain::{CanonicalJson, Disposition};
use giwri_grammar::{
    ClassifiedTest, Name, OutputPath, RouteComparison, RouteDetailEvidence, RouteRule, RouteRules,
    RouteWhen, ValuePath, ValueSource,
};
use giwri_ritual::{RouteRuleIdentity, normalized_route_rule_identity};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Successful JSON values owned by the routed Activation.
///
/// Construct this only from the Activation's authoritative successful
/// resolution. Failed attempts and retained Waking candidates are not
/// successful output facts and must not be placed here.
#[derive(Debug, Clone, PartialEq)]
pub struct SuccessfulJsonOutput {
    slots: BTreeMap<Name, CanonicalJson>,
}

impl SuccessfulJsonOutput {
    /// The successful JSON output slots available to output predicates.
    #[must_use]
    pub const fn new(slots: BTreeMap<Name, CanonicalJson>) -> Self {
        Self { slots }
    }

    /// The named successful JSON slots.
    #[must_use]
    pub const fn slots(&self) -> &BTreeMap<Name, CanonicalJson> {
        &self.slots
    }
}

/// The immutable typed inputs one route evaluation may inspect.
///
/// `semantic_values` is keyed by [`ValueSource`], so invocation values,
/// visit-scoped values, and exact resolution values remain distinct. The
/// values are already admitted JSON values; this evaluator requires a scalar
/// only when a predicate actually reads one.
#[derive(Debug, Clone, Copy)]
pub struct RouteFactInputs<'a> {
    /// The source Activation's authoritative final disposition.
    pub disposition: Disposition,
    /// Registered terminal detail, when its cause has one. A route may test
    /// disposition without requiring a physical attempt or detail record.
    pub terminal: Option<&'a TerminalClassification>,
    /// The validated physical result that governed the terminal fate, when
    /// one exists. Attempt predicates require it; disposition and detail
    /// predicates use `terminal` and cover no-Waking outcomes.
    pub waking_result: Option<&'a WakingResultRoutingFacts>,
    /// The routed Activation's authoritative successful JSON output. None is
    /// valid unless an output predicate needs it.
    pub own_successful_output: Option<&'a SuccessfulJsonOutput>,
    /// Exact invocation, visit, and resolution values available to value
    /// predicates.
    pub semantic_values: &'a BTreeMap<ValueSource, CanonicalJson>,
}

impl<'a> RouteFactInputs<'a> {
    /// Build one narrow set of facts for a route evaluation.
    #[must_use]
    pub const fn new(
        terminal: &'a TerminalClassification,
        waking_result: Option<&'a WakingResultRoutingFacts>,
        own_successful_output: Option<&'a SuccessfulJsonOutput>,
        semantic_values: &'a BTreeMap<ValueSource, CanonicalJson>,
    ) -> Self {
        Self {
            disposition: terminal.disposition(),
            terminal: Some(terminal),
            waking_result,
            own_successful_output,
            semantic_values,
        }
    }

    /// Build route facts for a disposition whose cause has no
    /// `TerminalClassification`, such as a boundary Capture or Publish.
    #[must_use]
    pub const fn from_disposition(
        disposition: Disposition,
        waking_result: Option<&'a WakingResultRoutingFacts>,
        own_successful_output: Option<&'a SuccessfulJsonOutput>,
        semantic_values: &'a BTreeMap<ValueSource, CanonicalJson>,
    ) -> Self {
        Self {
            disposition,
            terminal: None,
            waking_result,
            own_successful_output,
            semantic_values,
        }
    }
}

/// The deterministic result of evaluating one route declaration.
#[derive(Debug, Clone)]
pub struct RouteEvaluation {
    matched_rule_indices: Vec<usize>,
    matched_rule_identities: BTreeSet<RouteRuleIdentity>,
    selected_targets: BTreeSet<Name>,
}

impl RouteEvaluation {
    /// Authored positions of matched rules, for diagnostics only.
    ///
    /// These indices refer to the provided `RouteRules` vector and therefore
    /// change when its authored order changes. Use [`Self::matched_rule_identities`]
    /// for stable rule identities.
    #[must_use]
    pub fn matched_rule_indices(&self) -> &[usize] {
        &self.matched_rule_indices
    }

    /// The order-independent identities of matched rules, including the
    /// `otherwise` rule when fallback was used.
    #[must_use]
    pub const fn matched_rule_identities(&self) -> &BTreeSet<RouteRuleIdentity> {
        &self.matched_rule_identities
    }

    /// The union of all targets contributed by matched rules.
    #[must_use]
    pub const fn selected_targets(&self) -> &BTreeSet<Name> {
        &self.selected_targets
    }

    /// Convert the pure evaluation into the canonical match classification a
    /// durable `RouteDecision` records. This preserves the distinction between
    /// an ordinary empty-target match, explicit fallback, and no match.
    ///
    /// # Panics
    ///
    /// Panics only if an identity in this evaluation or an `otherwise` rule
    /// fails the canonical codec that created it. Rule errors are returned by
    /// [`evaluate_route`] before an evaluation is constructed.
    pub fn decision_match(&self, rules: &RouteRules) -> RouteDecisionMatch {
        let fallback = rules
            .0
            .iter()
            .find(|rule| matches!(rule.when, RouteWhen::Otherwise))
            .map(rule_identity)
            .transpose()
            .expect("otherwise rules always have a canonical identity");
        if let Some(fallback) = fallback
            && self.matched_rule_identities.contains(&fallback)
        {
            return RouteDecisionMatch::Fallback(
                CanonicalRouteRuleIdentity::from_rule_identity(&fallback)
                    .expect("evaluation identities use the validated route-rule codec"),
            );
        }
        if self.matched_rule_identities.is_empty() {
            return RouteDecisionMatch::NoMatch;
        }
        let rules = self
            .matched_rule_identities
            .iter()
            .map(CanonicalRouteRuleIdentity::from_rule_identity)
            .collect::<Result<Vec<_>, _>>()
            .expect("evaluation identities use the validated route-rule codec");
        RouteDecisionMatch::Rules(rules)
    }
}

impl PartialEq for RouteEvaluation {
    fn eq(&self, other: &Self) -> bool {
        self.matched_rule_identities == other.matched_rule_identities
            && self.selected_targets == other.selected_targets
    }
}

impl Eq for RouteEvaluation {}

/// Why a route could not be evaluated from the supplied typed facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteEvaluationError {
    /// An attempt predicate needs its governing validated physical result.
    MissingWakingResult,
    /// An output predicate needs the routed Activation's successful result.
    MissingSuccessfulOutput,
    /// A required slot or semantic value was absent from the supplied facts.
    MissingValue(String),
    /// A required declared JSON object member was absent.
    MissingField(String),
    /// A value the declaration promises to be scalar was not scalar.
    ExpectedScalar(String),
    /// A directly constructed route comparison violated the grammar's operand
    /// shape or homogeneous-membership guarantees.
    InvalidComparison(String),
    /// The supplied scalar kind differs from the predicate's literal kind.
    ScalarTypeMismatch(String),
    /// An ordering predicate did not receive an exact integer.
    ExpectedInteger(String),
    /// A directly constructed `RouteRules` value contained multiple fallbacks.
    MultipleFallbacks,
    /// The supplied `WakingResult` contradicts the source disposition or detail.
    InconsistentWakingResult,
    /// A matched rule could not be represented by canonical JSON bytes.
    UnrepresentableRuleIdentity(String),
}

impl fmt::Display for RouteEvaluationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingWakingResult => {
                f.write_str("an attempt route predicate requires its governing WakingResult facts")
            }
            Self::MissingSuccessfulOutput => {
                f.write_str("an output route predicate requires successful JSON output")
            }
            Self::MissingValue(path) => write!(f, "required route value '{path}' is absent"),
            Self::MissingField(path) => {
                write!(f, "required route JSON field '{path}' is absent")
            }
            Self::ExpectedScalar(path) => {
                write!(f, "route value '{path}' must be a JSON scalar")
            }
            Self::InvalidComparison(path) => {
                write!(f, "route comparison at '{path}' has invalid operands")
            }
            Self::ScalarTypeMismatch(path) => write!(
                f,
                "route value '{path}' has a different scalar type than its comparison"
            ),
            Self::ExpectedInteger(path) => {
                write!(f, "route value '{path}' must be an exact integer")
            }
            Self::MultipleFallbacks => {
                f.write_str("route rules contain more than one otherwise fallback")
            }
            Self::InconsistentWakingResult => f.write_str(
                "the governing WakingResult classification differs from the source terminal fate",
            ),
            Self::UnrepresentableRuleIdentity(error) => {
                write!(f, "matched route rule has no canonical identity: {error}")
            }
        }
    }
}

impl std::error::Error for RouteEvaluationError {}

/// Evaluate every ordinary rule and union its selected targets.
///
/// The fallback is considered only when no ordinary rule matched. A matching
/// ordinary rule with an empty target set still suppresses `otherwise`.
///
/// # Errors
///
/// Returns [`RouteEvaluationError`] when a predicate requires a missing or
/// malformed typed fact, or when a directly constructed rules value contains
/// multiple fallbacks.
pub fn evaluate_route(
    rules: &RouteRules,
    facts: RouteFactInputs<'_>,
) -> Result<RouteEvaluation, RouteEvaluationError> {
    if facts.waking_result.is_some_and(|result| {
        result.classification().disposition() != facts.disposition
            || facts
                .terminal
                .is_some_and(|terminal| result.classification() != terminal)
    }) {
        return Err(RouteEvaluationError::InconsistentWakingResult);
    }
    let mut matched_rule_indices = Vec::new();
    let mut matched_rule_identities = BTreeSet::new();
    let mut selected_targets = BTreeSet::new();
    let mut fallback_index = None;

    for (index, rule) in rules.0.iter().enumerate() {
        if matches!(rule.when, RouteWhen::Otherwise) {
            if fallback_index.replace(index).is_some() {
                return Err(RouteEvaluationError::MultipleFallbacks);
            }
            continue;
        }
        if matches_when(&rule.when, facts)? {
            matched_rule_indices.push(index);
            matched_rule_identities.insert(rule_identity(rule)?);
            selected_targets.extend(rule.targets.iter().cloned());
        }
    }

    if matched_rule_indices.is_empty()
        && let Some(index) = fallback_index
    {
        matched_rule_indices.push(index);
        let rule = &rules.0[index];
        matched_rule_identities.insert(rule_identity(rule)?);
        selected_targets.extend(rule.targets.iter().cloned());
    }

    Ok(RouteEvaluation {
        matched_rule_indices,
        matched_rule_identities,
        selected_targets,
    })
}

/// Whether one consumer-declared value, detail or attempt condition holds on
/// a producer's settled result (plan §4.3), evaluated by the same predicate
/// rules a route uses. A value test reads one of the producer's own JSON
/// slots and holds only on a resolution that has it; a detail or attempt
/// test needs the governing `WakingResult`, so a fate without one (a
/// cancellation) satisfies neither. Any other condition is not an observed
/// test and never holds here.
#[must_use]
pub fn observed_condition_holds(
    condition: &giwri_ritual::AdmissionCondition,
    disposition: Disposition,
    output: Option<&SuccessfulJsonOutput>,
    waking: Option<&WakingResultRoutingFacts>,
) -> bool {
    use giwri_ritual::AdmissionCondition;
    let when = match condition {
        AdmissionCondition::Value { path, comparison } => match &path.source {
            giwri_grammar::AdmissionValueSource::Slot(reference)
                if output.is_some_and(|output| output.slots.contains_key(&reference.slot)) =>
            {
                RouteWhen::Output {
                    path: OutputPath {
                        slot: reference.slot.clone(),
                        fields: path.fields.clone(),
                    },
                    comparison: comparison.clone(),
                }
            }
            _ => return false,
        },
        AdmissionCondition::Disposition {
            disposition,
            detail,
            attempt,
            ..
        } => RouteWhen::Classified {
            disposition: *disposition,
            test: match (detail, attempt) {
                (Some(detail), _) => ClassifiedTest::Detail(detail.clone()),
                (None, Some(attempt)) => ClassifiedTest::Attempt(*attempt),
                (None, None) => return false,
            },
        },
        AdmissionCondition::Outcome { .. } | AdmissionCondition::Exhausted(_) => return false,
    };
    let resolved = TerminalClassification::resolved();
    let terminal = waking
        .map(WakingResultRoutingFacts::classification)
        .or_else(|| (disposition == Disposition::Resolved).then_some(&resolved));
    let values = BTreeMap::new();
    let facts = RouteFactInputs {
        disposition,
        terminal,
        waking_result: waking,
        own_successful_output: output,
        semantic_values: &values,
    };
    matches!(matches_when(&when, facts), Ok(true))
}

fn rule_identity(rule: &RouteRule) -> Result<RouteRuleIdentity, RouteEvaluationError> {
    normalized_route_rule_identity(rule)
        .map_err(|error| RouteEvaluationError::UnrepresentableRuleIdentity(error.to_string()))
}

fn matches_when(
    when: &RouteWhen,
    facts: RouteFactInputs<'_>,
) -> Result<bool, RouteEvaluationError> {
    match when {
        RouteWhen::Output { path, comparison } => {
            if facts.disposition != Disposition::Resolved {
                return Ok(false);
            }
            let output = facts
                .own_successful_output
                .ok_or(RouteEvaluationError::MissingSuccessfulOutput)?;
            let value = output
                .slots
                .get(&path.slot)
                .ok_or_else(|| RouteEvaluationError::MissingValue(output_path_name(path)))?;
            let value = project_fields(value, &path.fields, &output_path_name(path))?;
            compare(value, comparison, &output_path_name(path))
        }
        RouteWhen::Classified { disposition, test } => {
            if facts.disposition != *disposition {
                return Ok(false);
            }
            match test {
                ClassifiedTest::Value { source, comparison } => {
                    let value = lookup_value(facts.semantic_values, source)?;
                    let value = project_fields(value, &source.fields, &source.to_string())?;
                    compare(value, comparison, &source.to_string())
                }
                ClassifiedTest::Detail(expected) => {
                    let Some(actual) = facts.terminal.and_then(TerminalClassification::detail)
                    else {
                        return Ok(false);
                    };
                    if actual.code() != expected.code {
                        return Ok(false);
                    }
                    Ok(expected.evidence.as_ref().is_none_or(|expected| {
                        detail_evidence_matches(actual.evidence(), expected)
                    }))
                }
                ClassifiedTest::Attempt(expected) => {
                    let result = facts
                        .waking_result
                        .ok_or(RouteEvaluationError::MissingWakingResult)?;
                    Ok(result.attempt().matches(*expected))
                }
            }
        }
        RouteWhen::Otherwise => Ok(false),
    }
}

fn lookup_value<'a>(
    values: &'a BTreeMap<ValueSource, CanonicalJson>,
    path: &ValuePath,
) -> Result<&'a CanonicalJson, RouteEvaluationError> {
    values
        .get(&path.source)
        .ok_or_else(|| RouteEvaluationError::MissingValue(path.source.to_string()))
}

fn project_fields<'a>(
    mut value: &'a CanonicalJson,
    fields: &[Name],
    base: &str,
) -> Result<&'a CanonicalJson, RouteEvaluationError> {
    let mut path = base.to_owned();
    for field in fields {
        path.push('.');
        path.push_str(field.as_str());
        value = value
            .members()
            .and_then(|members| {
                members
                    .iter()
                    .find(|(name, _)| name == field.as_str())
                    .map(|(_, value)| value)
            })
            .ok_or_else(|| RouteEvaluationError::MissingField(path.clone()))?;
    }
    Ok(value)
}

fn output_path_name(path: &OutputPath) -> String {
    let mut text = path.slot.to_string();
    for field in &path.fields {
        text.push('.');
        text.push_str(field.as_str());
    }
    text
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScalarKind {
    Null,
    Boolean,
    Number,
    String,
}

fn scalar_kind(value: &CanonicalJson) -> Option<ScalarKind> {
    if value.items().is_some() || value.members().is_some() {
        None
    } else if value.text().is_some() {
        Some(ScalarKind::String)
    } else if value.as_bool().is_some() {
        Some(ScalarKind::Boolean)
    } else if *value == CanonicalJson::null() {
        Some(ScalarKind::Null)
    } else {
        Some(ScalarKind::Number)
    }
}

fn comparison_kind(
    comparison: &RouteComparison,
    path: &str,
) -> Result<ScalarKind, RouteEvaluationError> {
    match comparison {
        RouteComparison::Eq(expected) => scalar_kind(expected)
            .ok_or_else(|| RouteEvaluationError::InvalidComparison(path.to_owned())),
        RouteComparison::In(expected) => {
            let Some(first) = expected.first() else {
                return Err(RouteEvaluationError::InvalidComparison(path.to_owned()));
            };
            let kind = scalar_kind(first)
                .ok_or_else(|| RouteEvaluationError::InvalidComparison(path.to_owned()))?;
            if expected
                .iter()
                .skip(1)
                .any(|candidate| scalar_kind(candidate) != Some(kind))
            {
                return Err(RouteEvaluationError::InvalidComparison(path.to_owned()));
            }
            Ok(kind)
        }
        RouteComparison::Lt(_)
        | RouteComparison::Le(_)
        | RouteComparison::Gt(_)
        | RouteComparison::Ge(_) => Ok(ScalarKind::Number),
    }
}

fn compare(
    actual: &CanonicalJson,
    comparison: &RouteComparison,
    path: &str,
) -> Result<bool, RouteEvaluationError> {
    let actual_kind =
        scalar_kind(actual).ok_or_else(|| RouteEvaluationError::ExpectedScalar(path.to_owned()))?;
    if actual_kind != comparison_kind(comparison, path)? {
        return Err(RouteEvaluationError::ScalarTypeMismatch(path.to_owned()));
    }
    match comparison {
        RouteComparison::Eq(expected) => Ok(actual == expected),
        RouteComparison::In(expected) => Ok(expected.iter().any(|candidate| actual == candidate)),
        RouteComparison::Lt(threshold) => integer_at(actual, path).map(|value| value < *threshold),
        RouteComparison::Le(threshold) => integer_at(actual, path).map(|value| value <= *threshold),
        RouteComparison::Gt(threshold) => integer_at(actual, path).map(|value| value > *threshold),
        RouteComparison::Ge(threshold) => integer_at(actual, path).map(|value| value >= *threshold),
    }
}

fn integer_at(value: &CanonicalJson, path: &str) -> Result<i64, RouteEvaluationError> {
    value
        .integral()
        .ok_or_else(|| RouteEvaluationError::ExpectedInteger(path.to_owned()))
}

fn detail_evidence_matches(actual: &TerminalEvidence, expected: &RouteDetailEvidence) -> bool {
    match (actual, expected) {
        (TerminalEvidence::ExitCode(actual), RouteDetailEvidence::ExitCode(expected))
        | (TerminalEvidence::Signal(actual), RouteDetailEvidence::Signal(expected)) => {
            actual == expected
        }
        (TerminalEvidence::Slot(actual), RouteDetailEvidence::Slot(expected)) => actual == expected,
        // The route grammar only allows evidence members registered by the
        // matching detail code, so a different typed member cannot match.
        _ => false,
    }
}

#[cfg(test)]
#[path = "route_evaluator/tests.rs"]
mod tests;
