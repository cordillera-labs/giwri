use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerRefusal, ConsumerRefusalCode as Code, ValidatedConsumerRitual};

const REPAIR: &str = include_str!("../../../giwri-cli/tests/fixtures/admission-repair.toml");
const REVIEW: &str = include_str!("../../../giwri-cli/tests/fixtures/admission-review-loop.toml");
const FEATURE: &str = include_str!("../../../giwri-cli/tests/fixtures/admission-feature-loop.toml");
const EXACT: &str = include_str!("../../../giwri-cli/tests/fixtures/admission-exact-reuse.toml");
const OVERLAP: &str =
    include_str!("../../../giwri-cli/tests/fixtures/admission-exit-outcome-overlap.toml");
const REVENANCE: &str =
    include_str!("../../../giwri-cli/tests/fixtures/admission-conditional-revenance.toml");
const UNCLAIMED: &str =
    include_str!("../../../giwri-cli/tests/fixtures/admission-unclaimed-exit.toml");

pub(super) fn validate(source: &str) -> Result<ValidatedConsumerRitual, ConsumerRefusal> {
    let value: toml::Value = toml::from_str(source).unwrap();
    let ritual = ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap();
    ValidatedConsumerRitual::validate(ritual)
}

fn replaced(source: &str, from: &str, to: &str) -> String {
    let changed = source.replacen(from, to, 1);
    assert_ne!(changed, source, "{from}");
    changed
}

fn refused(source: &str, from: &str, to: &str) -> (Code, String) {
    let refusal = validate(&replaced(source, from, to)).unwrap_err();
    (refusal.code(), refusal.location().to_owned())
}

#[test]
fn every_complete_specimen_is_accepted() {
    for source in [
        REPAIR, REVIEW, FEATURE, EXACT, OVERLAP, REVENANCE, UNCLAIMED,
    ] {
        assert_eq!(validate(source).map(drop), Ok(()));
    }
}

#[test]
fn an_accepted_ritual_reports_what_was_proved() {
    let validated = validate(REVIEW).unwrap();
    assert_eq!(validated.ritual().summons.len(), 7);
    assert_eq!(validated.loops().loops.len(), 1);
    assert!(validated.edges().len() > 7);
    assert!(validated.side_branch_scopes().is_empty());
    assert!(validated.timing_dependent_inputs().is_empty());
    // Ten visits of five members, plus `prepare` and `report`.
    assert_eq!(validated.work().total, 10 * 5 + 2);
}

#[test]
fn an_unguarded_split_lets_both_continuations_hold() {
    assert_eq!(
        refused(
            FEATURE,
            "when = { producer = \"test_shards\", outcome = \"pass\" }\n",
            "",
        ),
        (
            Code::NonExclusiveAlternatives,
            "ritual.summon.implement.again".to_owned()
        )
    );
}

#[test]
fn exact_reuse_needs_an_input_that_varies() {
    assert_eq!(
        refused(
            EXACT,
            "input = [{ from = \"job.iteration.number\", env = \"ROUND\" }]\n",
            "",
        ),
        (
            Code::ExactReuseWithoutVaryingInput,
            "ritual.summon.job.reuse".to_owned()
        )
    );
}

#[test]
fn overlapping_exit_labels_are_accepted() {
    let overlapping = replaced(
        OVERLAP,
        "outcomes.retry = { exit = 75 }",
        "outcomes.retry = { exit = [0, 75] }",
    );
    assert_eq!(validate(&overlapping).map(drop), Ok(()));
}

#[test]
fn only_an_optional_input_reads_an_earlier_visit() {
    let read = "{ from = \"review.state.plan\", target = \"/in/plan\", access = \"read\" },\n";
    let previous = format!(
        "{read}  {{ from = \"review.notes\", target = \"/in/previous.json\", access = \"read\", optional = true }},\n"
    );
    let optional = replaced(REVIEW, read, &previous);
    assert_eq!(validate(&optional).map(drop), Ok(()));
    assert_eq!(
        refused(&optional, ", optional = true", ""),
        (
            Code::NonOptionalBackEdgeInput,
            "ritual.summon.review.input[1]".to_owned()
        )
    );
}
