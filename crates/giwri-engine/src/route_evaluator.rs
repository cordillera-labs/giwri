//! Pure evaluation of the unordered predicates in one route declaration.
//!
//! Callers provide only the immutable facts named by the predicate vocabulary:
//! successful own JSON output, the source terminal classification, an optional
//! validated durable Waking result for attempt tests, and exact semantic values
//! keyed by their typed source. This module performs no lookup, I/O, or
//! scheduling. Missing facts and values that violate the scalar contract are
//! errors, not predicate nonmatches.

use crate::{TerminalClassification, TerminalEvidence, WakingResultRoutingFacts};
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
    /// The source Activation's authoritative terminal classification, even
    /// when it has no physical `WakingResult`.
    pub terminal: &'a TerminalClassification,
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
            terminal,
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
    /// The supplied `WakingResult` contradicts the source terminal classification.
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
    if facts
        .waking_result
        .is_some_and(|result| result.classification() != facts.terminal)
    {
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
            if facts.terminal.disposition() != Disposition::Resolved {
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
            if facts.terminal.disposition() != *disposition {
                return Ok(false);
            }
            match test {
                ClassifiedTest::Value { source, comparison } => {
                    let value = lookup_value(facts.semantic_values, source)?;
                    let value = project_fields(value, &source.fields, &source.to_string())?;
                    compare(value, comparison, &source.to_string())
                }
                ClassifiedTest::Detail(expected) => {
                    let Some(actual) = facts.terminal.detail() else {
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
mod tests {
    use super::*;
    use crate::{
        AttemptOutcome, CleanupOutcome, DispositionDetail, EvidenceRetention,
        SecretDeliveryProvenance, StdioFacts, TerminalClassification, WakingResult,
    };
    use giwri_domain::{
        ActivationId, ClockQuality, ObservationDuration, ObservationTimestamp, RecordId,
        RecordKind, WakingId,
    };
    use giwri_grammar::ValueSource;
    use giwri_sandbox::TerminalOutcome;

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    fn rules(source: &str) -> RouteRules {
        let document: toml::Value = toml::from_str(&format!("route = {source}")).unwrap();
        let value = &document["route"];
        RouteRules::from_authored(value, "route").unwrap()
    }

    fn json(source: &str) -> CanonicalJson {
        CanonicalJson::parse(source.as_bytes()).unwrap()
    }

    fn inputs<'a>(
        terminal: &'a TerminalClassification,
        waking_result: Option<&'a WakingResultRoutingFacts>,
        own_successful_output: Option<&'a SuccessfulJsonOutput>,
        semantic_values: &'a BTreeMap<ValueSource, CanonicalJson>,
    ) -> RouteFactInputs<'a> {
        RouteFactInputs::new(
            terminal,
            waking_result,
            own_successful_output,
            semantic_values,
        )
    }

    fn durable_facts(
        classification: TerminalClassification,
        outcome: AttemptOutcome,
    ) -> WakingResultRoutingFacts {
        WakingResultRoutingFacts::decode(
            &WakingResult::new(
                RecordId::generate(RecordKind::WakingResult),
                WakingId::generate(),
                ActivationId::generate(),
                classification,
                outcome,
                Vec::new(),
                StdioFacts::undrained(),
                EvidenceRetention::Always,
                Vec::new(),
                CleanupOutcome::Removed,
                SecretDeliveryProvenance::default(),
                ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
                ObservationDuration::from_millis(4),
            )
            .to_canonical_bytes(),
        )
        .unwrap()
    }

    fn resolved_facts() -> WakingResultRoutingFacts {
        durable_facts(
            TerminalClassification::resolved(),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        )
    }

    #[test]
    fn overlapping_rules_union_targets_and_are_independent_of_declaration_order() {
        let values = BTreeMap::from([
            (
                ValueSource::parse("invocation.tier").unwrap(),
                json(r#""gold""#),
            ),
            (ValueSource::parse("visit.number").unwrap(), json("3")),
        ]);
        let terminal = resolved_facts();
        let a = rules(
            r#"[{ when = { disposition = "resolved", value = "invocation.tier", eq = "gold" }, to = ["left"] }, { when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = ["right", "shared"] }]"#,
        );
        let b = rules(
            r#"[{ when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = ["right", "shared"] }, { when = { disposition = "resolved", value = "invocation.tier", eq = "gold" }, to = ["left"] }]"#,
        );
        let a = evaluate_route(
            &a,
            inputs(terminal.classification(), Some(&terminal), None, &values),
        )
        .unwrap();
        let b = evaluate_route(
            &b,
            inputs(terminal.classification(), Some(&terminal), None, &values),
        )
        .unwrap();
        assert_eq!(a.matched_rule_indices(), &[0, 1]);
        assert_eq!(a.matched_rule_identities(), b.matched_rule_identities());
        assert_eq!(a, b);
        assert_eq!(
            a.selected_targets(),
            &BTreeSet::from([name("left"), name("right"), name("shared")])
        );
        assert_eq!(a.selected_targets(), b.selected_targets());
    }

    #[test]
    fn otherwise_runs_only_after_no_ordinary_match_including_empty_target_match() {
        let terminal = resolved_facts();
        let empty_match = rules(
            r#"[{ when = { disposition = "execution_failed", detail = { code = "timeout" } }, to = [] }, { when = "otherwise", to = ["fallback"] }]"#,
        );
        let empty = evaluate_route(
            &empty_match,
            inputs(
                terminal.classification(),
                Some(&terminal),
                None,
                &BTreeMap::new(),
            ),
        )
        .unwrap();
        assert_eq!(empty.matched_rule_indices(), &[1]);
        assert_eq!(
            empty.selected_targets(),
            &BTreeSet::from([name("fallback")])
        );

        let suppressed = rules(
            r#"[{ when = { output = "decision.ready", eq = true }, to = [] }, { when = "otherwise", to = ["fallback"] }]"#,
        );
        let output = SuccessfulJsonOutput::new(BTreeMap::from([(
            name("decision"),
            json(r#"{"ready":true}"#),
        )]));
        let result = evaluate_route(
            &suppressed,
            inputs(
                terminal.classification(),
                Some(&terminal),
                Some(&output),
                &BTreeMap::new(),
            ),
        )
        .unwrap();
        assert_eq!(result.matched_rule_indices(), &[0]);
        assert!(result.selected_targets().is_empty());
    }

    #[test]
    fn detail_evidence_and_attempt_subtypes_use_durable_route_facts() {
        let signal_classification =
            TerminalClassification::detailed(DispositionDetail::signalled(9));
        let signal = durable_facts(
            signal_classification.clone(),
            AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
        );
        let route = rules(
            r#"[{ when = { disposition = "execution_failed", detail = { code = "signalled", signal = 9 } }, to = ["signal"] }, { when = { disposition = "execution_failed", attempt = { kind = "signalled", signal = 9 } }, to = ["attempt"] }]"#,
        );
        let result = evaluate_route(
            &route,
            inputs(
                &signal_classification,
                Some(&signal),
                None,
                &BTreeMap::new(),
            ),
        )
        .unwrap();
        assert_eq!(
            result.selected_targets(),
            &BTreeSet::from([name("attempt"), name("signal")])
        );

        let exited_classification =
            TerminalClassification::detailed(DispositionDetail::nonzero_exit(3));
        let exited = durable_facts(
            exited_classification.clone(),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
        );
        let attempt_route = rules(
            r#"[{ when = { disposition = "execution_failed", attempt = { kind = "exited", code = 2 } }, to = ["two"] }, { when = { disposition = "execution_failed", attempt = { kind = "exited", code = 3 } }, to = ["three"] }]"#,
        );
        let result = evaluate_route(
            &attempt_route,
            inputs(
                &exited_classification,
                Some(&exited),
                None,
                &BTreeMap::new(),
            ),
        )
        .unwrap();
        assert_eq!(result.matched_rule_indices(), &[1]);
        assert_eq!(result.selected_targets(), &BTreeSet::from([name("three")]));
    }

    #[test]
    fn output_and_value_paths_compare_scalars_without_coercion() {
        let terminal = resolved_facts();
        let output = SuccessfulJsonOutput::new(BTreeMap::from([(
            name("assessment"),
            json(r#"{"score": 82, "passed": true}"#),
        )]));
        let values = BTreeMap::from([(
            ValueSource::parse("review.result").unwrap(),
            json(r#"{"verdict":"accept"}"#),
        )]);
        let route = rules(
            r#"[{ when = { output = "assessment.score", ge = 80 }, to = ["publish"] }, { when = { disposition = "resolved", value = "review.result.verdict", eq = "accept" }, to = ["advance"] }, { when = { output = "assessment.passed", eq = true }, to = ["report"] }]"#,
        );
        let result = evaluate_route(
            &route,
            inputs(
                terminal.classification(),
                Some(&terminal),
                Some(&output),
                &values,
            ),
        )
        .unwrap();
        assert_eq!(result.matched_rule_indices(), &[0, 1, 2]);
        assert_eq!(
            result.selected_targets(),
            &BTreeSet::from([name("advance"), name("publish"), name("report")])
        );

        let mismatched = rules(
            r#"[{ when = { output = "assessment.score", eq = "82" }, to = ["wrong-type"] }]"#,
        );
        assert!(matches!(
            evaluate_route(
                &mismatched,
                inputs(
                    terminal.classification(),
                    Some(&terminal),
                    Some(&output),
                    &values
                )
            ),
            Err(RouteEvaluationError::ScalarTypeMismatch(_))
        ));

        let scalar_nonmatch = rules(
            r#"[{ when = { output = "assessment.score", eq = 99 }, to = ["not-selected"] }]"#,
        );
        let result = evaluate_route(
            &scalar_nonmatch,
            inputs(
                terminal.classification(),
                Some(&terminal),
                Some(&output),
                &values,
            ),
        )
        .unwrap();
        assert!(result.matched_rule_indices().is_empty());
        assert!(result.selected_targets().is_empty());
    }

    #[test]
    fn membership_and_each_integer_boundary_operator_use_exact_scalars() {
        let terminal = resolved_facts();
        let values = BTreeMap::from([
            (ValueSource::parse("visit.number").unwrap(), json("3")),
            (
                ValueSource::parse("invocation.tier").unwrap(),
                json(r#""gold""#),
            ),
        ]);
        let route = rules(
            r#"[{ when = { disposition = "resolved", value = "visit.number", lt = 4 }, to = ["lt"] }, { when = { disposition = "resolved", value = "visit.number", le = 3 }, to = ["le"] }, { when = { disposition = "resolved", value = "visit.number", gt = 2 }, to = ["gt"] }, { when = { disposition = "resolved", value = "visit.number", ge = 3 }, to = ["ge"] }, { when = { disposition = "resolved", value = "invocation.tier", in = ["gold", "silver"] }, to = ["in"] }]"#,
        );
        let result = evaluate_route(
            &route,
            inputs(terminal.classification(), Some(&terminal), None, &values),
        )
        .unwrap();
        assert_eq!(
            result.selected_targets(),
            &BTreeSet::from([name("ge"), name("gt"), name("in"), name("le"), name("lt"),])
        );
    }

    #[test]
    fn absent_declared_value_and_required_field_fail_closed() {
        let terminal = resolved_facts();
        let source_route = rules(
            r#"[{ when = { disposition = "resolved", value = "invocation.mode", eq = "safe" }, to = ["safe"] }]"#,
        );
        assert!(matches!(
            evaluate_route(
                &source_route,
                inputs(
                    terminal.classification(),
                    Some(&terminal),
                    None,
                    &BTreeMap::new()
                )
            ),
            Err(RouteEvaluationError::MissingValue(_))
        ));

        let output = SuccessfulJsonOutput::new(BTreeMap::from([(
            name("assessment"),
            json(r#"{"score": 82}"#),
        )]));
        let field_route = rules(
            r#"[{ when = { output = "assessment.verdict", eq = "accept" }, to = ["advance"] }]"#,
        );
        assert!(matches!(
            evaluate_route(
                &field_route,
                inputs(
                    terminal.classification(),
                    Some(&terminal),
                    Some(&output),
                    &BTreeMap::new()
                )
            ),
            Err(RouteEvaluationError::MissingField(_))
        ));

        let resolved = TerminalClassification::resolved();
        let absent_terminal = rules(
            r#"[{ when = { disposition = "resolved", attempt = { kind = "exited", code = 0 } }, to = ["next"] }]"#,
        );
        assert!(matches!(
            evaluate_route(
                &absent_terminal,
                inputs(&resolved, None, None, &BTreeMap::new())
            ),
            Err(RouteEvaluationError::MissingWakingResult)
        ));

        let absent_output =
            rules(r#"[{ when = { output = "assessment.score", ge = 80 }, to = ["advance"] }]"#);
        assert!(matches!(
            evaluate_route(
                &absent_output,
                inputs(&resolved, None, None, &BTreeMap::new())
            ),
            Err(RouteEvaluationError::MissingSuccessfulOutput)
        ));
    }

    #[test]
    fn output_predicates_nonmatch_on_unresolved_no_waking_terminals() {
        let terminal = TerminalClassification::detailed(DispositionDetail::nonzero_exit(1));
        let output_rule = RouteRule {
            when: RouteWhen::Output {
                path: OutputPath::parse("decision.ready").unwrap(),
                comparison: RouteComparison::Eq(json("true")),
            },
            targets: BTreeSet::from([name("advance")]),
        };
        let fallback = rules(r#"[{ when = "otherwise", to = ["recover"] }]"#)
            .0
            .remove(0);
        let route = RouteRules(vec![output_rule, fallback.clone()]);
        let present_output = SuccessfulJsonOutput::new(BTreeMap::from([(
            name("decision"),
            json(r#"{"ready":true}"#),
        )]));

        for own_output in [None, Some(&present_output)] {
            let result = evaluate_route(
                &route,
                inputs(&terminal, None, own_output, &BTreeMap::new()),
            )
            .unwrap();
            assert_eq!(
                result.selected_targets(),
                &BTreeSet::from([name("recover")])
            );
            assert_eq!(result.matched_rule_identities().len(), 1);
            assert_eq!(
                result.matched_rule_identities().first(),
                Some(&giwri_ritual::normalized_route_rule_identity(&fallback).unwrap())
            );
        }
    }

    #[test]
    fn directly_constructed_invalid_comparisons_return_errors_instead_of_panicking() {
        let terminal = resolved_facts();
        let output = SuccessfulJsonOutput::new(BTreeMap::from([(
            name("decision"),
            json(r#"{"ready":true}"#),
        )]));
        for comparison in [
            RouteComparison::Eq(json("{}")),
            RouteComparison::In(Vec::new()),
            RouteComparison::In(vec![json("[]")]),
            RouteComparison::In(vec![json("true"), json("1")]),
        ] {
            let malformed = RouteRules(vec![RouteRule {
                when: RouteWhen::Output {
                    path: OutputPath::parse("decision.ready").unwrap(),
                    comparison,
                },
                targets: BTreeSet::from([name("advance")]),
            }]);
            assert!(matches!(
                evaluate_route(
                    &malformed,
                    inputs(
                        terminal.classification(),
                        Some(&terminal),
                        Some(&output),
                        &BTreeMap::new(),
                    )
                ),
                Err(RouteEvaluationError::InvalidComparison(_))
            ));
        }
    }

    #[test]
    fn ordering_requires_an_exact_integer_and_disposition_mismatch_is_a_nonmatch() {
        let terminal = resolved_facts();
        let fractional =
            BTreeMap::from([(ValueSource::parse("visit.number").unwrap(), json("3.5"))]);
        let integer_route = rules(
            r#"[{ when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = ["next"] }]"#,
        );
        assert!(matches!(
            evaluate_route(
                &integer_route,
                inputs(
                    terminal.classification(),
                    Some(&terminal),
                    None,
                    &fractional
                )
            ),
            Err(RouteEvaluationError::ExpectedInteger(_))
        ));

        let mismatching = rules(
            r#"[{ when = { disposition = "execution_failed", detail = { code = "timeout" } }, to = ["recover"] }]"#,
        );
        let result = evaluate_route(
            &mismatching,
            inputs(
                terminal.classification(),
                Some(&terminal),
                None,
                &BTreeMap::new(),
            ),
        )
        .unwrap();
        assert!(result.matched_rule_indices().is_empty());
        assert!(result.selected_targets().is_empty());
    }

    #[test]
    fn disposition_and_detail_routes_cover_a_no_waking_terminal_fate() {
        let terminal =
            TerminalClassification::detailed(DispositionDetail::input_conflicted(vec![]));
        let route = rules(
            r#"[{ when = { disposition = "input_conflicted", detail = { code = "input_conflicted" } }, to = ["resolve-conflict"] }]"#,
        );
        let result =
            evaluate_route(&route, inputs(&terminal, None, None, &BTreeMap::new())).unwrap();
        assert_eq!(
            result.selected_targets(),
            &BTreeSet::from([name("resolve-conflict")])
        );
    }
}
