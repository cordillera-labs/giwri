//! Canonical representation of parsed route predicates.
//!
//! Route rules and their target names are sets: their authored order and
//! repetitions do not change their meaning. Each predicate is represented by
//! closed, tagged JSON records so distinct typed predicate variants remain
//! distinct in canonical bytes.

use crate::document_normalization::{canonical_set, member};
use giwri_domain::{
    CanonicalJson, CanonicalJsonError, SecretUnavailable, SetupStage, SetupStep, UnavailableReason,
};
use giwri_grammar::{
    ClassifiedTest, PreLaunchMatch, RouteAttempt, RouteComparison, RouteDetail,
    RouteDetailEvidence, RouteRule, RouteRules, RouteWhen,
};

/// Stable identity of one rule, encoded as its canonical full-rule record.
///
/// The record includes both the predicate and its target set, so rules that
/// contribute different targets have different identities. Its bytes do not
/// depend on authored rule order or target order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteRuleIdentity(Vec<u8>);

impl RouteRuleIdentity {
    /// The canonical JSON bytes that identify this rule.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Return the stable canonical identity of one route rule.
///
/// # Errors
///
/// Returns [`CanonicalJsonError::InexactInteger`] if a directly constructed
/// ordering comparison uses a threshold outside canonical JSON's exact integer
/// range.
pub fn normalized_route_rule_identity(
    rule: &RouteRule,
) -> Result<RouteRuleIdentity, CanonicalJsonError> {
    Ok(RouteRuleIdentity(
        route_rule_record(rule)?.to_canonical_bytes(),
    ))
}

/// The version-neutral canonical JSON record of a parsed set of route rules.
///
/// Rules and targets are ordered by their canonical JSON bytes and duplicate
/// records are removed. Membership comparison thresholds are required to be
/// exactly representable by canonical JSON; parsed route rules already enforce
/// this, while this function also handles directly constructed values safely.
///
/// # Errors
///
/// Returns [`CanonicalJsonError::InexactInteger`] if a directly constructed
/// comparison contains a threshold outside the exact JSON integer range.
pub fn normalized_route_rules_record(
    rules: &RouteRules,
) -> Result<CanonicalJson, CanonicalJsonError> {
    let records = rules
        .0
        .iter()
        .map(route_rule_record)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(CanonicalJson::array(canonical_set(records)))
}

fn route_rule_record(rule: &RouteRule) -> Result<CanonicalJson, CanonicalJsonError> {
    let targets = rule
        .targets
        .iter()
        .map(|target| CanonicalJson::string(target.as_str()))
        .collect();
    Ok(CanonicalJson::object_of_distinct_members(vec![
        member("when", route_when_record(&rule.when)?),
        member("to", CanonicalJson::array(canonical_set(targets))),
    ]))
}

fn route_when_record(when: &RouteWhen) -> Result<CanonicalJson, CanonicalJsonError> {
    let record = match when {
        RouteWhen::Output { path, comparison } => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("output")),
            member(
                "path",
                CanonicalJson::object_of_distinct_members(vec![
                    member("slot", CanonicalJson::string(path.slot.as_str())),
                    member(
                        "fields",
                        CanonicalJson::array(
                            path.fields
                                .iter()
                                .map(|field| CanonicalJson::string(field.as_str())),
                        ),
                    ),
                ]),
            ),
            member("comparison", comparison_record(comparison)?),
        ]),
        RouteWhen::Classified { disposition, test } => {
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("classified")),
                member("disposition", CanonicalJson::string(disposition.key())),
                member("test", classified_test_record(test)?),
            ])
        }
        RouteWhen::Otherwise => CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("otherwise"),
        )]),
    };
    Ok(record)
}

fn classified_test_record(test: &ClassifiedTest) -> Result<CanonicalJson, CanonicalJsonError> {
    match test {
        ClassifiedTest::Value { source, comparison } => {
            Ok(CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("value")),
                member("source", CanonicalJson::string(source.to_string())),
                member("comparison", comparison_record(comparison)?),
            ]))
        }
        ClassifiedTest::Detail(detail) => Ok(CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("detail")),
            member("detail", detail_record(detail)),
        ])),
        ClassifiedTest::Attempt(attempt) => Ok(CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("attempt")),
            member("attempt", attempt_record(*attempt)),
        ])),
    }
}

fn comparison_record(comparison: &RouteComparison) -> Result<CanonicalJson, CanonicalJsonError> {
    comparison_record_with(comparison, CanonicalJson::exact_integer)
}

/// The canonical record of a comparison whose ordering thresholds are already
/// known to be exact, as every parsed threshold is; one that is not would be
/// clamped rather than refused.
pub(crate) fn exact_comparison_record(comparison: &RouteComparison) -> CanonicalJson {
    let Ok(record) = comparison_record_with(comparison, |threshold| {
        Ok::<_, std::convert::Infallible>(CanonicalJson::saturating_integer(i128::from(threshold)))
    });
    record
}

fn comparison_record_with<E>(
    comparison: &RouteComparison,
    threshold: impl Fn(i64) -> Result<CanonicalJson, E>,
) -> Result<CanonicalJson, E> {
    let (operator, operand) = match comparison {
        RouteComparison::Eq(value) => ("eq", member("value", value.clone())),
        RouteComparison::In(values) => (
            "in",
            member(
                "values",
                CanonicalJson::array(canonical_set(values.clone())),
            ),
        ),
        RouteComparison::Lt(value) => ("lt", member("threshold", threshold(*value)?)),
        RouteComparison::Le(value) => ("le", member("threshold", threshold(*value)?)),
        RouteComparison::Gt(value) => ("gt", member("threshold", threshold(*value)?)),
        RouteComparison::Ge(value) => ("ge", member("threshold", threshold(*value)?)),
    };
    Ok(CanonicalJson::object_of_distinct_members(vec![
        member("operator", CanonicalJson::string(operator)),
        operand,
    ]))
}

pub(crate) fn detail_record(detail: &RouteDetail) -> CanonicalJson {
    let mut members = vec![member("code", CanonicalJson::string(detail.code.keyword()))];
    if let Some(evidence) = &detail.evidence {
        match evidence {
            RouteDetailEvidence::ExitCode(code) => {
                members.push(member("exit_code", CanonicalJson::integer(*code)));
            }
            RouteDetailEvidence::Signal(signal) => {
                members.push(member("signal", CanonicalJson::integer(*signal)));
            }
            RouteDetailEvidence::Slot(slot) => {
                members.push(member("slot", CanonicalJson::string(slot.as_str())));
            }
        }
    }
    CanonicalJson::object_of_distinct_members(members)
}

pub(crate) fn attempt_record(attempt: RouteAttempt) -> CanonicalJson {
    match attempt {
        RouteAttempt::Exited(code) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("exited")),
            member("code", CanonicalJson::integer(code)),
        ]),
        RouteAttempt::Signalled(signal) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("signalled")),
            member("signal", CanonicalJson::integer(signal)),
        ]),
        RouteAttempt::TimedOut => CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("timed_out"),
        )]),
        RouteAttempt::NeverLaunched(prelaunch) => prelaunch_record(prelaunch),
    }
}

fn prelaunch_record(prelaunch: PreLaunchMatch) -> CanonicalJson {
    let mut members = vec![member("kind", CanonicalJson::string("never_launched"))];
    match prelaunch {
        PreLaunchMatch::SandboxUnavailable(reason) => {
            members.push(member(
                "category",
                CanonicalJson::string("sandbox_unavailable"),
            ));
            push_optional_keyword(
                &mut members,
                "reason",
                reason.map(UnavailableReason::keyword),
            );
        }
        PreLaunchMatch::SandboxRefused => {
            members.push(member("category", CanonicalJson::string("sandbox_refused")));
        }
        PreLaunchMatch::SandboxSetupFailed { stage, step } => {
            members.push(member(
                "category",
                CanonicalJson::string("sandbox_setup_failed"),
            ));
            push_optional_keyword(&mut members, "stage", stage.map(SetupStage::keyword));
            push_optional_keyword(&mut members, "step", step.map(SetupStep::keyword));
        }
        PreLaunchMatch::SandboxSpawnFailed => members.push(member(
            "category",
            CanonicalJson::string("sandbox_spawn_failed"),
        )),
        PreLaunchMatch::SecretUnavailable(reason) => {
            members.push(member(
                "category",
                CanonicalJson::string("secret_unresolved"),
            ));
            push_optional_keyword(
                &mut members,
                "reason",
                reason.map(SecretUnavailable::keyword),
            );
        }
        PreLaunchMatch::CaptureUnenforceable => members.push(member(
            "category",
            CanonicalJson::string("capture_unenforceable"),
        )),
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn push_optional_keyword(
    members: &mut Vec<(String, CanonicalJson)>,
    name: &str,
    value: Option<&'static str>,
) {
    if let Some(value) = value {
        members.push(member(name, CanonicalJson::string(value)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_rules(source: &str) -> RouteRules {
        let document = toml::from_str::<toml::Table>(&format!("route = {source}"))
            .expect("the route source is valid TOML");
        RouteRules::from_authored(&document["route"], "route").expect("the route rules are valid")
    }

    fn bytes(source: &str) -> Vec<u8> {
        normalized_route_rules_record(&parse_rules(source))
            .expect("parsed route rules are representable")
            .to_canonical_bytes()
    }

    #[test]
    fn rule_and_target_order_and_duplicates_do_not_change_canonical_bytes() {
        let authored = r#"[
            { when = { output = "review.score", ge = 4 }, to = ["publish", "notify", "publish"] },
            { when = "otherwise", to = ["archive"] }
        ]"#;
        let permuted = r#"[
            { when = "otherwise", to = ["archive", "archive"] },
            { when = { output = "review.score", ge = 4 }, to = ["notify", "publish"] }
        ]"#;
        assert_eq!(bytes(authored), bytes(permuted));
    }

    #[test]
    fn individual_rule_identity_does_not_depend_on_its_position() {
        let authored = parse_rules(
            r#"[
                { when = { output = "review.score", ge = 4 }, to = ["publish", "notify"] },
                { when = "otherwise", to = ["archive"] }
            ]"#,
        );
        let permuted = parse_rules(
            r#"[
                { when = "otherwise", to = ["archive"] },
                { when = { output = "review.score", ge = 4 }, to = ["notify", "publish"] }
            ]"#,
        );
        let authored_rule = authored
            .0
            .iter()
            .find(|rule| matches!(rule.when, RouteWhen::Output { .. }))
            .unwrap();
        let permuted_rule = permuted
            .0
            .iter()
            .find(|rule| matches!(rule.when, RouteWhen::Output { .. }))
            .unwrap();
        assert_eq!(
            normalized_route_rule_identity(authored_rule).unwrap(),
            normalized_route_rule_identity(permuted_rule).unwrap()
        );
        let identity = normalized_route_rule_identity(authored_rule).unwrap();
        assert!(identity.as_bytes().starts_with(b"{"));
    }

    #[test]
    fn distinct_rules_and_targets_change_canonical_bytes() {
        let rule = r#"[{ when = { output = "review.score", ge = 4 }, to = ["publish"] }]"#;
        let other_predicate =
            r#"[{ when = { output = "review.score", gt = 4 }, to = ["publish"] }]"#;
        let other_target = r#"[{ when = { output = "review.score", ge = 4 }, to = ["notify"] }]"#;
        assert_ne!(bytes(rule), bytes(other_predicate));
        assert_ne!(bytes(rule), bytes(other_target));
    }

    #[test]
    fn every_predicate_and_typed_prelaunch_variant_has_a_canonical_record() {
        let rules = parse_rules(
            r#"[
                { when = { output = "review.score", eq = 4 }, to = ["a"] },
                { when = { output = "review.score", in = [3, 4] }, to = ["b"] },
                { when = { output = "review.score", lt = 4 }, to = ["c"] },
                { when = { output = "review.score", le = 4 }, to = ["d"] },
                { when = { output = "review.score", gt = 4 }, to = ["e"] },
                { when = { output = "review.score", ge = 4 }, to = ["f"] },
                { when = { disposition = "resolved", source = "review.score", eq = 4 }, to = ["g"] },
                { when = { disposition = "execution_failed", detail = { code = "nonzero_exit", exit_code = 2 } }, to = ["h"] },
                { when = { disposition = "execution_failed", detail = { code = "signalled", signal = 9 } }, to = ["i"] },
                { when = { disposition = "contract_failed", detail = { code = "slot_missing", slot = "report" } }, to = ["j"] },
                { when = { disposition = "execution_failed", detail = { code = "timeout" } }, to = ["j2"] },
                { when = { disposition = "execution_failed", attempt = { kind = "exited", exit_code = 2 } }, to = ["k"] },
                { when = { disposition = "execution_failed", attempt = { kind = "signalled", signal = 9 } }, to = ["l"] },
                { when = { disposition = "execution_failed", attempt = { kind = "timed_out" } }, to = ["m"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_unavailable" } }, to = ["n"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_unavailable", reason = "helper-missing" } }, to = ["o"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_refused" } }, to = ["p"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_setup_failed" } }, to = ["q"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_setup_failed", stage = "namespace-creation" } }, to = ["r"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_setup_failed", step = "unshare" } }, to = ["s"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_setup_failed", stage = "namespace-creation", step = "unshare" } }, to = ["t"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "sandbox_spawn_failed" } }, to = ["u"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "secret_unresolved" } }, to = ["v"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "secret_unresolved", reason = "absent" } }, to = ["w"] },
                { when = { disposition = "execution_failed", attempt = { kind = "never_launched", category = "capture_unenforceable" } }, to = ["x"] },
                { when = "otherwise", to = ["z"] }
            ]"#,
        );

        let normalized = normalized_route_rules_record(&rules).unwrap();
        let bytes = normalized.to_canonical_bytes();
        let reparsed = CanonicalJson::parse(&bytes).unwrap();
        assert_eq!(reparsed.to_canonical_bytes(), bytes);
        assert_eq!(normalized.items().unwrap().len(), rules.0.len());
    }

    #[test]
    fn inexact_direct_threshold_returns_an_error_instead_of_rounding() {
        let rules = RouteRules(vec![RouteRule {
            when: RouteWhen::Output {
                path: giwri_grammar::OutputPath {
                    slot: giwri_grammar::Name::new("score").unwrap(),
                    fields: Vec::new(),
                },
                comparison: RouteComparison::Ge(i64::MAX),
            },
            targets: [giwri_grammar::Name::new("publish").unwrap()]
                .into_iter()
                .collect(),
        }]);
        assert!(matches!(
            normalized_route_rules_record(&rules),
            Err(CanonicalJsonError::InexactInteger(i64::MAX))
        ));
    }
}
