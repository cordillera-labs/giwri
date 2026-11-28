//! Canonical records of the typed atoms an admission condition and an
//! outcome selector compare: value comparisons, terminal details, and
//! physical-attempt predicates.
//!
//! Each is a closed, tagged JSON record, so distinct typed variants remain
//! distinct in canonical bytes.

use crate::document_normalization::{canonical_set, member};
use giwri_domain::{CanonicalJson, SecretUnavailable, SetupStage, SetupStep, UnavailableReason};
use giwri_grammar::{AttemptTest, DetailEvidence, DetailTest, PreLaunchMatch, ValueComparison};

/// The canonical record of a comparison whose ordering thresholds are already
/// known to be exact, as every parsed threshold is; one that is not would be
/// clamped rather than refused.
pub(crate) fn exact_comparison_record(comparison: &ValueComparison) -> CanonicalJson {
    let Ok(record) = comparison_record_with(comparison, |threshold| {
        Ok::<_, std::convert::Infallible>(CanonicalJson::saturating_integer(i128::from(threshold)))
    });
    record
}

fn comparison_record_with<E>(
    comparison: &ValueComparison,
    threshold: impl Fn(i64) -> Result<CanonicalJson, E>,
) -> Result<CanonicalJson, E> {
    let (operator, operand) = match comparison {
        ValueComparison::Eq(value) => ("eq", member("value", value.clone())),
        ValueComparison::In(values) => (
            "in",
            member(
                "values",
                CanonicalJson::array(canonical_set(values.clone())),
            ),
        ),
        ValueComparison::Lt(value) => ("lt", member("threshold", threshold(*value)?)),
        ValueComparison::Le(value) => ("le", member("threshold", threshold(*value)?)),
        ValueComparison::Gt(value) => ("gt", member("threshold", threshold(*value)?)),
        ValueComparison::Ge(value) => ("ge", member("threshold", threshold(*value)?)),
    };
    Ok(CanonicalJson::object_of_distinct_members(vec![
        member("operator", CanonicalJson::string(operator)),
        operand,
    ]))
}

pub(crate) fn detail_record(detail: &DetailTest) -> CanonicalJson {
    let mut members = vec![member("code", CanonicalJson::string(detail.code.keyword()))];
    if let Some(evidence) = &detail.evidence {
        match evidence {
            DetailEvidence::ExitCode(code) => {
                members.push(member("exit_code", CanonicalJson::integer(*code)));
            }
            DetailEvidence::Signal(signal) => {
                members.push(member("signal", CanonicalJson::integer(*signal)));
            }
            DetailEvidence::Slot(slot) => {
                members.push(member("slot", CanonicalJson::string(slot.as_str())));
            }
        }
    }
    CanonicalJson::object_of_distinct_members(members)
}

pub(crate) fn attempt_record(attempt: AttemptTest) -> CanonicalJson {
    match attempt {
        AttemptTest::Exited(code) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("exited")),
            member("code", CanonicalJson::integer(code)),
        ]),
        AttemptTest::Signalled(signal) => CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("signalled")),
            member("signal", CanonicalJson::integer(signal)),
        ]),
        AttemptTest::TimedOut => CanonicalJson::object_of_distinct_members(vec![member(
            "kind",
            CanonicalJson::string("timed_out"),
        )]),
        AttemptTest::NeverLaunched(prelaunch) => prelaunch_record(prelaunch),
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
    use giwri_domain::DetailCode;
    use giwri_grammar::ConsumerControl;

    fn condition(when: &str) -> giwri_grammar::AdmissionPredicate {
        let table: toml::Value = toml::from_str(&format!("when = {when}")).unwrap();
        ConsumerControl::from_authored(&table, "summon")
            .unwrap()
            .when
            .unwrap()
    }

    fn attempt(text: &str) -> AttemptTest {
        match condition(&format!(
            "{{ producer = \"p\", disposition = \"execution_failed\", attempt = {text} }}"
        )) {
            giwri_grammar::AdmissionPredicate::Atom(
                giwri_grammar::AdmissionAtom::Disposition {
                    attempt: Some(attempt),
                    ..
                },
            ) => attempt,
            other => panic!("not an attempt atom: {other:?}"),
        }
    }

    /// Every physical-attempt and pre-launch variant has its own closed
    /// record, and no two variants share one.
    #[test]
    fn every_attempt_and_typed_prelaunch_variant_has_a_distinct_record() {
        let records: Vec<Vec<u8>> = [
            "{ kind = \"exited\", exit_code = 2 }",
            "{ kind = \"signalled\", signal = 9 }",
            "{ kind = \"timed_out\" }",
            "{ kind = \"never_launched\", category = \"sandbox_unavailable\" }",
            "{ kind = \"never_launched\", category = \"sandbox_unavailable\", reason = \"helper-missing\" }",
            "{ kind = \"never_launched\", category = \"sandbox_refused\" }",
            "{ kind = \"never_launched\", category = \"sandbox_setup_failed\" }",
            "{ kind = \"never_launched\", category = \"sandbox_setup_failed\", stage = \"namespace-creation\" }",
            "{ kind = \"never_launched\", category = \"sandbox_setup_failed\", step = \"unshare\" }",
            "{ kind = \"never_launched\", category = \"sandbox_setup_failed\", stage = \"namespace-creation\", step = \"unshare\" }",
            "{ kind = \"never_launched\", category = \"sandbox_spawn_failed\" }",
            "{ kind = \"never_launched\", category = \"secret_unresolved\" }",
            "{ kind = \"never_launched\", category = \"secret_unresolved\", reason = \"absent\" }",
            "{ kind = \"never_launched\", category = \"capture_unenforceable\" }",
        ]
        .into_iter()
        .map(|text| attempt_record(attempt(text)).to_canonical_bytes())
        .collect();
        let distinct: std::collections::BTreeSet<_> = records.iter().collect();
        assert_eq!(distinct.len(), records.len());
    }

    #[test]
    fn every_comparison_and_detail_evidence_has_a_distinct_record() {
        let comparisons = [
            ValueComparison::Eq(CanonicalJson::integer(4)),
            ValueComparison::In(vec![CanonicalJson::integer(4), CanonicalJson::integer(3)]),
            ValueComparison::Lt(4),
            ValueComparison::Le(4),
            ValueComparison::Gt(4),
            ValueComparison::Ge(4),
        ];
        let records: std::collections::BTreeSet<_> = comparisons
            .iter()
            .map(|comparison| exact_comparison_record(comparison).to_canonical_bytes())
            .collect();
        assert_eq!(records.len(), comparisons.len());
        assert_eq!(
            exact_comparison_record(&ValueComparison::In(vec![
                CanonicalJson::integer(3),
                CanonicalJson::integer(4)
            ])),
            exact_comparison_record(&comparisons[1]),
            "a set of values is order-free"
        );

        let details = [
            DetailTest {
                code: DetailCode::NonzeroExit,
                evidence: Some(DetailEvidence::ExitCode(2)),
            },
            DetailTest {
                code: DetailCode::Signalled,
                evidence: Some(DetailEvidence::Signal(9)),
            },
            DetailTest {
                code: DetailCode::SlotMissing,
                evidence: Some(DetailEvidence::Slot(
                    giwri_grammar::Name::new("report").unwrap(),
                )),
            },
            DetailTest {
                code: DetailCode::Timeout,
                evidence: None,
            },
        ];
        let records: std::collections::BTreeSet<_> = details
            .iter()
            .map(|detail| detail_record(detail).to_canonical_bytes())
            .collect();
        assert_eq!(records.len(), details.len());
    }
}
