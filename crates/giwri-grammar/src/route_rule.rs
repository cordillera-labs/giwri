//! One unordered route rule, including its exact local predicate shape.
//!
//! Graph validation later proves slot shape, visit scope, and target edges.
//! This parser refuses contradictory or malformed local authoring first.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::{route_rule, route_when};
use crate::{Name, RouteAttempt, RouteComparison, RouteDetail, ValuePath};
use giwri_domain::Disposition;
use std::collections::BTreeSet;

/// A slot of the source Summon, optionally projected through required JSON
/// object fields. It does not repeat the producer's name in authored syntax.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OutputPath {
    pub slot: Name,
    pub fields: Vec<Name>,
}

impl OutputPath {
    /// Parse `slot[.required_field...]` without resolving the slot's shape.
    ///
    /// # Errors
    ///
    /// Refuses empty or noncanonical path components.
    pub fn parse(text: &str) -> std::result::Result<Self, crate::NameError> {
        let mut names = text.split('.').map(Name::new);
        // `str::split` always yields at least one item, including for the
        // empty string; no absent-first-component recovery is possible here.
        let slot = names.next().unwrap_or(Err(crate::NameError::Empty))?;
        let fields = names.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Self { slot, fields })
    }
}

/// The additional typed fact conjoined with an explicit disposition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassifiedTest {
    Value {
        source: ValuePath,
        comparison: RouteComparison,
    },
    Detail(RouteDetail),
    Attempt(RouteAttempt),
}

/// The three local forms of one routing condition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteWhen {
    /// Matches a required, successful own-output JSON scalar.
    Output {
        path: OutputPath,
        comparison: RouteComparison,
    },
    /// Matches a disposition and exactly one additional typed fact.
    Classified {
        disposition: Disposition,
        test: ClassifiedTest,
    },
    /// Matches only if no ordinary rule matched, even one with no targets.
    Otherwise,
}

/// One rule contributes an unordered target set when its predicate matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteRule {
    pub when: RouteWhen,
    pub targets: BTreeSet<Name>,
}

/// Authored route rules with duplicate full rules coalesced. Rule order is
/// retained only for source diagnostics; semantics and normalization are sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteRules(pub Vec<RouteRule>);

impl RouteRules {
    /// Parse a complete `route` array and enforce the sole fallback rule.
    ///
    /// # Errors
    ///
    /// Refuses malformed members and multiple authored `otherwise` rules.
    // clone-accepted: The route-list wrapper provides its own located public parser; its deduplication and fallback uniqueness are not another declaration parser's responsibility.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut rules = Vec::new();
        let mut has_fallback = false;
        for entry in value.array()? {
            let rule = RouteRule::from_authored(entry.value(), entry.location())?;
            if matches!(rule.when, RouteWhen::Otherwise) {
                if has_fallback {
                    return Err(entry.error(DefinitionErrorKind::InvalidRouteRule(
                        "otherwise may appear only once".to_owned(),
                    )));
                }
                has_fallback = true;
            }
            if !rules.contains(&rule) {
                rules.push(rule);
            }
        }
        Ok(Self(rules))
    }
}

impl RouteRule {
    /// Parse one authored `{ when = ..., to = [...] }` value.
    ///
    /// # Errors
    ///
    /// Refuses unknown keys, duplicate or misspelled targets, and malformed
    /// or contradictory local predicate forms.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        let value = ValueReader::new(location, value);
        let mut reader = value.table()?;
        let when = RouteWhen::parse(&reader.required(route_rule::WHEN)?)?;
        let targets = reader
            .required(route_rule::TO)?
            .array()?
            .into_iter()
            .map(|entry| entry.name())
            .collect::<Result<BTreeSet<_>>>()?;
        reader.finish()?;
        Ok(Self { when, targets })
    }
}

impl RouteWhen {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        if let Ok(text) = value.string() {
            return if text == route_when::OTHERWISE {
                Ok(Self::Otherwise)
            } else {
                Err(value.error(DefinitionErrorKind::InvalidRouteRule(
                    "the only string predicate is 'otherwise'".to_owned(),
                )))
            };
        }
        let mut reader = value.table()?;
        let output = reader.optional(route_when::OUTPUT);
        let disposition = reader.optional(route_when::DISPOSITION);
        let source = reader.optional(route_when::SOURCE);
        let detail = reader.optional(route_when::DETAIL);
        let attempt = reader.optional(route_when::ATTEMPT);
        let predicate = if let Some(output) = output {
            if disposition.is_some() || source.is_some() || detail.is_some() || attempt.is_some() {
                return Err(value.error(DefinitionErrorKind::InvalidRouteRule(
                    "output cannot be combined with disposition, source, detail, or attempt"
                        .to_owned(),
                )));
            }
            let path = OutputPath::parse(output.string()?).map_err(|error| {
                output.error(DefinitionErrorKind::InvalidRouteRule(error.to_string()))
            })?;
            let comparison = RouteComparison::parse_from(&mut reader, value)?;
            Self::Output { path, comparison }
        } else {
            let disposition = disposition.ok_or_else(|| {
                value.error(DefinitionErrorKind::InvalidRouteRule(
                    "a table predicate requires output or disposition".to_owned(),
                ))
            })?;
            let disposition = Disposition::from_key(disposition.string()?).ok_or_else(|| {
                disposition.error(DefinitionErrorKind::InvalidRouteRule(
                    "unknown terminal disposition".to_owned(),
                ))
            })?;
            let count = usize::from(source.is_some())
                + usize::from(detail.is_some())
                + usize::from(attempt.is_some());
            if count != 1 {
                return Err(value.error(DefinitionErrorKind::InvalidRouteRule(
                    "disposition requires exactly one of source, detail, or attempt".to_owned(),
                )));
            }
            let test = if let Some(source) = source {
                let source = ValuePath::parse(source.string()?).map_err(|error| {
                    source.error(DefinitionErrorKind::InvalidValueSource(error))
                })?;
                let comparison = RouteComparison::parse_from(&mut reader, value)?;
                ClassifiedTest::Value { source, comparison }
            } else if let Some(detail) = detail {
                let detail = RouteDetail::from_authored(detail.value(), detail.location())?;
                if detail.code.disposition() != disposition {
                    return Err(value.error(DefinitionErrorKind::InvalidRouteRule(
                        "detail code does not belong to the stated disposition".to_owned(),
                    )));
                }
                ClassifiedTest::Detail(detail)
            } else {
                let attempt = attempt.expect("one of source, detail, or attempt is present");
                let attempt = RouteAttempt::from_authored(attempt.value(), attempt.location())?;
                if !attempt.permits_disposition(disposition) {
                    return Err(value.error(DefinitionErrorKind::InvalidRouteRule(
                        "physical attempt cannot have the stated disposition".to_owned(),
                    )));
                }
                ClassifiedTest::Attempt(attempt)
            };
            Self::Classified { disposition, test }
        };
        reader.finish()?;
        Ok(predicate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> std::result::Result<RouteRule, DefinitionError> {
        let value = toml::Value::Table(toml::from_str(text).unwrap());
        RouteRule::from_authored(&value, "ritual.summon.review.route[0]")
    }

    #[test]
    fn parses_output_classified_and_otherwise_rules() {
        let output = parse(
            "when = { output = 'assessment.score', ge = 80 }\nto = ['report', 'publish', 'report']",
        )
        .unwrap();
        assert_eq!(output.targets.len(), 2);
        assert!(matches!(output.when, RouteWhen::Output { .. }));
        let classified = parse("when = { disposition = 'contract_failed', detail = { code = 'slot_missing' } }\nto = ['recover']").unwrap();
        assert!(matches!(
            classified.when,
            RouteWhen::Classified {
                test: ClassifiedTest::Detail(_),
                ..
            }
        ));
        let value = parse(
            "when = { disposition = 'resolved', source = 'invocation.tier', eq = 'high' }\nto = []",
        )
        .unwrap();
        assert!(matches!(
            value.when,
            RouteWhen::Classified {
                test: ClassifiedTest::Value { .. },
                ..
            }
        ));
        assert!(value.targets.is_empty());
        let attempt = parse(
            "when = { disposition = 'execution_failed', attempt = { kind = 'exited', exit_code = 2 } }\nto = ['recover']",
        )
        .unwrap();
        assert!(matches!(
            attempt.when,
            RouteWhen::Classified {
                test: ClassifiedTest::Attempt(RouteAttempt::Exited(2)),
                ..
            }
        ));
        assert_eq!(
            parse("when = 'otherwise'\nto = []").unwrap().when,
            RouteWhen::Otherwise
        );
    }

    #[test]
    fn local_contradictions_and_extra_fields_refuse() {
        for text in [
            "when = { output = 'bad..path', eq = 1 }\nto = []",
            "when = { output = 'score', unknown = 1 }\nto = []",
            "when = { output = 'score', eq = 1 }\nextra = true",
            "when = { disposition = 'not_a_disposition', source = 'invocation.tier', eq = 1 }\nto = []",
            "when = { disposition = 'resolved', source = 'bad..path', eq = 1 }\nto = []",
            "when = { disposition = 'resolved', detail = { code = 'not_a_detail' } }\nto = []",
            "when = { output = 'score', eq = 1, disposition = 'resolved' }\nto = []",
            "when = { disposition = 'resolved' }\nto = []",
            "when = { disposition = 'resolved', detail = { code = 'slot_missing' } }\nto = []",
            "when = { disposition = 'resolved', source = 'invocation.tier', detail = { code = 'timeout' }, eq = 1 }\nto = []",
            "when = { disposition = 'resolved', attempt = { kind = 'timed_out' }, eq = 1 }\nto = []",
            "when = { disposition = 'resolved', attempt = { kind = 'timed_out' } }\nto = []",
            "when = 'other'\nto = []",
            "when = { disposition = 'resolved', value = 'invocation.tier', eq = 1 }\nto = []", // obsolete authored spelling
            "when = { output = 'assessment.score', eq = 1 }\nto = ['bad name']",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn table_predicate_requires_a_supported_test_and_rejects_non_table_predicates() {
        for text in [
            "when = {}\nto = []",
            "when = 'anything-else'\nto = []",
            "when = { disposition = 'resolved', source = 'invocation.tier' }\nto = []",
            "when = { output = 1 }\nto = []",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn rule_set_coalesces_identical_rules_but_refuses_repeated_fallback() {
        let document = toml::Value::Table(toml::from_str::<toml::Table>(
            "rules = [{ when = { output = 'score', ge = 1 }, to = ['a'] }, { when = { output = 'score', ge = 1 }, to = ['a'] }]",
        ).unwrap());
        let rules = RouteRules::from_authored(&document["rules"], "route").unwrap();
        assert_eq!(rules.0.len(), 1);
        let repeated = toml::Value::Table(
            toml::from_str::<toml::Table>(
                "rules = [{ when = 'otherwise', to = [] }, { when = 'otherwise', to = [] }]",
            )
            .unwrap(),
        );
        assert!(RouteRules::from_authored(&repeated["rules"], "route").is_err());
    }
}
