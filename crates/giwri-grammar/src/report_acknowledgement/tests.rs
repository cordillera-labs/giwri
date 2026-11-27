use super::{ReportKind, ReportQualifier};
use crate::{ConsumerRitual, DefinitionErrorKind};
use std::collections::BTreeSet;

const HEAD: &str = "name = \"r\"\nentries = [\"a\"]\n";
const SUMMON: &str = "[summon.a]\ncommand = [\"x\"]\n";

fn parsed(acknowledge: &str) -> Result<ConsumerRitual, crate::DefinitionError> {
    let value: toml::Value = toml::from_str(&format!("{HEAD}{acknowledge}{SUMMON}")).unwrap();
    ConsumerRitual::from_authored(&value, "ritual")
}

fn refused(acknowledge: &str) -> (String, DefinitionErrorKind) {
    let error = parsed(acknowledge).expect_err("the acknowledgement is refused");
    (error.location().to_owned(), error.kind().clone())
}

fn invalid(acknowledge: &str, location: &str) {
    let (at, kind) = refused(acknowledge);
    assert_eq!(at, location, "{kind}");
    assert!(
        matches!(kind, DefinitionErrorKind::InvalidAcknowledgement(_)),
        "{kind}"
    );
}

#[test]
fn every_qualifier_form_is_read_by_node_and_code() {
    let ritual = parsed(
        "[acknowledge.a]\nunhandled_failure = [\"execution_failed\", \"contract_failed\"]\nunhandled_exhaustion = true\ntiming_dependent_input = [\"b.f\", \"a.f\"]\n[acknowledge.g]\ncohort_uncounted_result = [\"approve+changes\"]\n",
    )
    .unwrap();
    let a = &ritual.acknowledge[&crate::Name::new("a").unwrap()];
    assert_eq!(
        a[&ReportKind::UnhandledFailure],
        BTreeSet::from([
            ReportQualifier::Named("contract_failed".to_owned()),
            ReportQualifier::Named("execution_failed".to_owned()),
        ])
    );
    assert_eq!(
        a[&ReportKind::UnhandledExhaustion],
        BTreeSet::from([ReportQualifier::Whole])
    );
    assert_eq!(
        a[&ReportKind::TimingDependentInput],
        BTreeSet::from([
            ReportQualifier::Named("a.f".to_owned()),
            ReportQualifier::Named("b.f".to_owned()),
        ])
    );
    let g = &ritual.acknowledge[&crate::Name::new("g").unwrap()];
    assert_eq!(
        g[&ReportKind::CohortUncountedResult],
        BTreeSet::from([ReportQualifier::Named("approve+changes".to_owned())])
    );
    assert!(parsed("").unwrap().acknowledge.is_empty());
}

#[test]
fn every_code_is_its_own_keyword() {
    for kind in ReportKind::ALL {
        assert_eq!(ReportKind::of_keyword(kind.keyword()), Some(kind));
    }
    assert_eq!(
        ReportKind::ALL.map(ReportKind::keyword).to_vec(),
        crate::vocabulary::ritual_document::acknowledge::KEYS
    );
    assert_eq!(ReportKind::of_keyword("unhandled"), None);
}

#[test]
fn a_malformed_acknowledgement_is_refused_where_it_is_written() {
    let (at, kind) = refused("[acknowledge.a]\nunhandled = true\n");
    assert_eq!(at, "ritual.acknowledge.a.unhandled");
    assert_eq!(
        kind,
        DefinitionErrorKind::UnknownKey("unhandled".to_owned())
    );
    invalid("[acknowledge.a]\n", "ritual.acknowledge.a");
    invalid(
        "[acknowledge.a]\nunhandled_exhaustion = false\n",
        "ritual.acknowledge.a.unhandled_exhaustion",
    );
    invalid(
        "[acknowledge.a]\nunhandled_failure = [\"execution_failed\", \"execution_failed\"]\n",
        "ritual.acknowledge.a.unhandled_failure[1]",
    );
    let (at, kind) = refused("[acknowledge.a]\nunhandled_failure = []\n");
    assert_eq!(at, "ritual.acknowledge.a.unhandled_failure");
    assert_eq!(kind, DefinitionErrorKind::EmptyList);
    let (at, _) = refused("[acknowledge.a]\nunhandled_outcome = [1]\n");
    assert_eq!(at, "ritual.acknowledge.a.unhandled_outcome[0]");
    let (at, _) = refused("[acknowledge.a]\ntiming_dependent_input = [0]\n");
    assert_eq!(at, "ritual.acknowledge.a.timing_dependent_input[0]");
    let (at, kind) = refused("[acknowledge]\n\"a b\" = { unhandled_exhaustion = true }\n");
    assert_eq!(at, "ritual.acknowledge.a b");
    assert!(
        matches!(kind, DefinitionErrorKind::InvalidName(_)),
        "{kind}"
    );
    let (at, _) = refused("[acknowledge]\na = true\n");
    assert_eq!(at, "ritual.acknowledge.a");
    let (at, _) = refused("acknowledge = 1\n");
    assert_eq!(at, "ritual.acknowledge");
}
