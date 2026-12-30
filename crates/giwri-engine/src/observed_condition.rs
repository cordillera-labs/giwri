//! Whether one consumer-declared value, detail or attempt condition holds on
//! a producer's settled result (plan §4.3).
//!
//! An outcome or exhaustion condition is read off the settled result itself
//! by the admission projection; these three are *observed* tests, each of
//! which reads one fact of the settlement: a JSON slot the producer resolved,
//! the detail of its governing terminal classification, or the shape of its
//! governing attempt.

use crate::{DispositionDetail, RecordedAttempt, TerminalEvidence};
use giwri_domain::{CanonicalJson, Disposition};
use giwri_grammar::{AdmissionValueSource, DetailEvidence, DetailTest, Name};
use giwri_ritual::AdmissionCondition;
use std::collections::BTreeMap;

/// Whether `condition` holds on one settled result.
///
/// A value test reads one of the producer's own JSON slots, `outputs`, and
/// holds only on a resolution that has it. A detail test reads the detail the
/// producer settled with, and an attempt test the attempt that settled it, so
/// a fate with neither (a cancellation) satisfies no such test. An outcome or exhaustion condition is not an observed
/// test and never holds here.
#[must_use]
pub fn observed_condition_holds(
    condition: &AdmissionCondition,
    disposition: Disposition,
    outputs: Option<&BTreeMap<Name, CanonicalJson>>,
    actual: Option<&DispositionDetail>,
    attempted: Option<RecordedAttempt>,
) -> bool {
    match condition {
        AdmissionCondition::Value { path, comparison } => {
            let AdmissionValueSource::Slot(reference) = &path.source else {
                return false;
            };
            disposition == Disposition::Resolved
                && outputs
                    .and_then(|outputs| outputs.get(&reference.slot))
                    .and_then(|value| project(value, &path.fields))
                    .is_some_and(|value| comparison.accepts(value))
        }
        AdmissionCondition::Disposition {
            disposition: expected,
            detail,
            attempt,
            ..
        } => {
            *expected == disposition
                && match (detail, attempt) {
                    (Some(detail), _) => actual.is_some_and(|actual| detail_holds(actual, detail)),
                    (None, Some(attempt)) => {
                        attempted.is_some_and(|attempted| attempted.matches(*attempt))
                    }
                    (None, None) => false,
                }
        }
        AdmissionCondition::Outcome { .. } | AdmissionCondition::Exhausted(_) => false,
    }
}

/// The value at `fields` beneath `value`, when every one is a member: the one
/// projection `when` value tests and value outcome selectors share.
pub(crate) fn project<'a>(value: &'a CanonicalJson, fields: &[Name]) -> Option<&'a CanonicalJson> {
    fields.iter().try_fold(value, |value, field| {
        value.members().and_then(|members| {
            members
                .iter()
                .find(|(name, _)| name == field.as_str())
                .map(|(_, value)| value)
        })
    })
}

/// The settled detail has `detail`'s code, and the evidence member it names
/// when it names one.
fn detail_holds(actual: &DispositionDetail, detail: &DetailTest) -> bool {
    actual.code() == detail.code
        && detail
            .evidence
            .as_ref()
            .is_none_or(|expected| evidence_matches(actual.evidence(), expected))
}

fn evidence_matches(actual: &TerminalEvidence, expected: &DetailEvidence) -> bool {
    match (actual, expected) {
        (TerminalEvidence::ExitCode(actual), DetailEvidence::ExitCode(expected))
        | (TerminalEvidence::Signal(actual), DetailEvidence::Signal(expected)) => {
            actual == expected
        }
        (TerminalEvidence::Slot(actual), DetailEvidence::Slot(expected)) => actual == expected,
        // A detail test may name only an evidence member its code registers.
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::DetailCode;
    use giwri_grammar::{AdmissionValuePath, SlotRef, ValueComparison};

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn value_test(fields: &[&str], comparison: ValueComparison) -> AdmissionCondition {
        AdmissionCondition::Value {
            path: AdmissionValuePath {
                source: AdmissionValueSource::Slot(SlotRef::parse("gate.verdict").unwrap()),
                fields: fields.iter().map(|field| name(field)).collect(),
            },
            comparison,
        }
    }

    fn verdict(score: i32) -> BTreeMap<Name, CanonicalJson> {
        BTreeMap::from([(
            name("verdict"),
            CanonicalJson::object_of_distinct_members(vec![(
                "score".to_owned(),
                CanonicalJson::integer(score),
            )]),
        )])
    }

    #[test]
    fn a_value_test_reads_a_resolved_json_slot_field() {
        let outputs = verdict(7);
        let holds = |condition: &AdmissionCondition, disposition| {
            observed_condition_holds(condition, disposition, Some(&outputs), None, None)
        };
        let resolved = Disposition::Resolved;
        assert!(holds(
            &value_test(&["score"], ValueComparison::Eq(CanonicalJson::integer(7))),
            resolved
        ));
        assert!(holds(
            &value_test(
                &["score"],
                ValueComparison::In(vec![CanonicalJson::integer(1), CanonicalJson::integer(7)])
            ),
            resolved
        ));
        for (comparison, expected) in [
            (ValueComparison::Lt(8), true),
            (ValueComparison::Le(7), true),
            (ValueComparison::Gt(7), false),
            (ValueComparison::Ge(7), true),
        ] {
            assert_eq!(
                holds(&value_test(&["score"], comparison), resolved),
                expected
            );
        }
        // Not resolved, a missing slot or field, or a non-integral ordering.
        let seven = || ValueComparison::Eq(CanonicalJson::integer(7));
        assert!(!holds(
            &value_test(&["score"], seven()),
            Disposition::ExecutionFailed
        ));
        assert!(!holds(&value_test(&["absent"], seven()), resolved));
        assert!(!holds(&value_test(&[], ValueComparison::Lt(8)), resolved));
        assert!(!observed_condition_holds(
            &value_test(&["score"], seven()),
            resolved,
            None,
            None,
            None
        ));
        // Only a slot is an observed value source.
        let invocation = AdmissionCondition::Value {
            path: AdmissionValuePath {
                source: AdmissionValueSource::Invocation(name("tier")),
                fields: Vec::new(),
            },
            comparison: seven(),
        };
        assert!(!holds(&invocation, resolved));
    }

    /// A `when` value test and an outcome value selector are one projection
    /// and one comparison: the test holds exactly where
    /// `ValueComparison::accepts` holds on the projected field.
    #[test]
    fn a_value_test_is_the_shared_projection_and_comparison() {
        let nested = CanonicalJson::parse(br#"{"a":{"b":{"c":3}}}"#).unwrap();
        let fields = [name("a"), name("b"), name("c")];
        assert_eq!(project(&nested, &fields), Some(&CanonicalJson::integer(3)));
        assert_eq!(
            project(&nested, &fields[..1])
                .and_then(CanonicalJson::members)
                .map(<[_]>::len),
            Some(1)
        );
        assert_eq!(project(&nested, &[name("a"), name("x")]), None);
        let outputs = BTreeMap::from([(name("verdict"), nested.clone())]);
        for comparison in [
            ValueComparison::Eq(CanonicalJson::integer(3)),
            ValueComparison::In(vec![CanonicalJson::integer(2), CanonicalJson::integer(4)]),
            ValueComparison::Lt(3),
            ValueComparison::Le(3),
            ValueComparison::Gt(2),
            ValueComparison::Ge(4),
        ] {
            assert_eq!(
                observed_condition_holds(
                    &value_test(&["a", "b", "c"], comparison.clone()),
                    Disposition::Resolved,
                    Some(&outputs),
                    None,
                    None
                ),
                comparison.accepts(&CanonicalJson::integer(3)),
                "{comparison:?}"
            );
        }
    }

    #[test]
    fn outcome_exhaustion_and_bare_disposition_conditions_are_not_observed_tests() {
        let outputs = verdict(1);
        for condition in [
            AdmissionCondition::Outcome {
                producer: name("gate"),
                any_of: std::collections::BTreeSet::from([name("done")]),
            },
            AdmissionCondition::Exhausted(name("gate")),
            AdmissionCondition::Disposition {
                producer: name("gate"),
                disposition: Disposition::Resolved,
                detail: None,
                attempt: None,
            },
        ] {
            assert!(!observed_condition_holds(
                &condition,
                Disposition::Resolved,
                Some(&outputs),
                None,
                None
            ));
        }
    }

    #[test]
    fn a_detail_test_reads_the_settled_detail_whatever_settled_it() {
        let condition = |code| AdmissionCondition::Disposition {
            producer: name("site"),
            disposition: Disposition::ContractFailed,
            detail: Some(DetailTest {
                code,
                evidence: None,
            }),
            attempt: None,
        };
        let detail = DispositionDetail::mapped_key_invalid(3);
        for (code, actual, expected) in [
            (DetailCode::MappedKeyInvalid, Some(&detail), true),
            (DetailCode::MappedKeyDuplicate, Some(&detail), false),
            (DetailCode::MappedKeyInvalid, None, false),
        ] {
            let holds = observed_condition_holds(
                &condition(code),
                Disposition::ContractFailed,
                None,
                actual,
                None,
            );
            assert_eq!(holds, expected, "{code:?}");
        }
    }

    #[test]
    fn detail_evidence_matches_only_its_own_member() {
        let slot = name("plan");
        for (actual, expected, holds) in [
            (
                TerminalEvidence::ExitCode(3),
                DetailEvidence::ExitCode(3),
                true,
            ),
            (
                TerminalEvidence::ExitCode(3),
                DetailEvidence::ExitCode(4),
                false,
            ),
            (TerminalEvidence::Signal(9), DetailEvidence::Signal(9), true),
            (
                TerminalEvidence::Slot(slot.clone()),
                DetailEvidence::Slot(slot.clone()),
                true,
            ),
            (TerminalEvidence::Absent, DetailEvidence::Signal(9), false),
        ] {
            assert_eq!(evidence_matches(&actual, &expected), holds);
        }
    }
}
