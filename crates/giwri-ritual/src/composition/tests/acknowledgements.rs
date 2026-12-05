//! Acknowledgements across the Alcove boundary (plan 1.6; review 2 N1–N3,
//! review 3 N9).

use super::happy::SHARDED;
use super::*;
use giwri_grammar::{ReportKind, ReportQualifier};

fn report<'c>(
    composition: &'c Composition,
    kind: ReportKind,
    subject: &str,
    qualifier: &str,
) -> Option<&'c crate::TopologyDiagnostic> {
    composition
        .ritual()
        .topology()
        .diagnostics
        .iter()
        .find(|found| {
            found.code == kind
                && found.subject == name(subject)
                && found.qualifier == ReportQualifier::Named(qualifier.to_owned())
        })
}

/// [`PARENT`] whose loop sends `build: fail` back to `implement`.
fn looping(acknowledge: &str) -> String {
    format!(
        "{}{acknowledge}",
        concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nname = \"loop\"\nentries = [\"implement\"]\ndefault-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\ncapabilities = []\n",
            "[ritual.argument.rounds]\nkind = \"json\"\nshape = { type = \"integer\", min = 1, max = 3 }\ndefault = 2\n",
            "[ritual.summon.implement]\ncommand = [\"true\"]\n",
            "max_visits = { from = \"invocation.rounds\" }\n",
            "again = { producer = \"build\", outcome = \"fail\" }\n",
            "state.work = { kind = \"tree\", initial = \"project.capture\", previous = \"implement.work\" }\n",
            "input = [{ from = \"implement.state.work\", target = \"/in/work\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
            "[ritual.alcove.build]\n",
            "input.source = { kind = \"tree\", from = \"implement.work\" }\n",
            "output.artifacts = { kind = \"tree\" }\n",
            "output.log = { kind = \"file\" }\n",
            "outcomes = [\"pass\", \"fail\"]\n",
        )
    )
}

#[test]
fn a_fill_acknowledgement_on_its_result_never_hides_a_parent_report() {
    let composition = composed(PARENT, &[("build", BUILD)]);
    let fail = report(
        &composition,
        ReportKind::UnhandledOutcome,
        "build/compile",
        "fail",
    )
    .expect("nothing in the parent routes build: fail");
    assert!(
        !fail.acknowledged,
        "the fill's standalone acknowledgement must not reach the composed graph"
    );
}

#[test]
fn with_the_parent_handler_the_dropped_fill_entry_is_not_stale() {
    let composition = composed(&looping(""), &[("build", BUILD)]);
    assert!(
        report(
            &composition,
            ReportKind::UnhandledOutcome,
            "build/compile",
            "fail"
        )
        .is_none()
    );
}

#[test]
fn a_fill_entry_on_an_internal_node_still_marks_its_report() {
    let composition = composed(&two_alcoves(), &[("build", BUILD), ("test", SHARDED)]);
    let timing = report(
        &composition,
        ReportKind::TimingDependentInput,
        "test/summary",
        "test/unit.report",
    )
    .expect("the fail-fast group makes the summary's read timing-dependent");
    assert!(timing.acknowledged);
}

#[test]
fn a_stale_fill_entry_is_refused_in_the_fill() {
    let stale = format!(
        "{}",
        SHARDED.replace(
            "summary = { timing_dependent_input = [\"unit.report\"] }",
            "summary = { timing_dependent_input = [\"unit.report\"], side_branch_per_visit = true }",
        )
    );
    let refusal = refused(&two_alcoves(), &[("build", BUILD), ("test", &stale)]);
    assert_eq!(
        located(&refusal),
        (
            "admission:StaleAcknowledgement".to_owned(),
            Component::Fill(name("test")),
            "ritual.acknowledge.summary.side_branch_per_visit".to_owned()
        ),
        "{refusal}"
    );
}

#[test]
fn an_alcove_keyed_entry_beside_the_parents_own_handler_is_stale() {
    let refusal = refused(
        &looping("[ritual.acknowledge]\nbuild = { unhandled_outcome = [\"fail\"] }\n"),
        &[("build", BUILD)],
    );
    assert_eq!(
        located(&refusal),
        (
            "admission:StaleAcknowledgement".to_owned(),
            Component::Root,
            "ritual.acknowledge.build.unhandled_outcome".to_owned()
        ),
        "{refusal}"
    );
}

/// A build fill whose internal `triage` also claims the result's `fail`.
fn triaging() -> String {
    format!(
        "{BUILD}[ritual.summon.triage]\ncommand = [\"true\"]\nwhen = {{ producer = \"compile\", outcome = \"fail\" }}\n"
    )
    .replace("compile = { unhandled_outcome = [\"fail\"] }\n", "")
}

#[test]
fn an_alcove_keyed_entry_claimed_by_parent_and_fill_alike_is_stale() {
    let refusal = refused(
        &looping("[ritual.acknowledge]\nbuild = { unhandled_outcome = [\"fail\"] }\n"),
        &[("build", &triaging())],
    );
    assert_eq!(code(&refusal), "admission:StaleAcknowledgement");
    assert_eq!(refusal.component(), &Component::Root);
}

#[test]
fn an_alcove_keyed_entry_claimed_only_inside_the_fill_is_exempt() {
    let parent =
        format!("{PARENT}[ritual.acknowledge]\nbuild = {{ unhandled_outcome = [\"fail\"] }}\n");
    composed(&parent, &[("build", &triaging())]);
}

#[test]
fn an_alcove_keyed_disposition_absent_under_this_fill_is_exempt() {
    let parent = format!(
        "{}[ritual.acknowledge]\ntest = {{ unhandled_failure = [\"contract_failed\"] }}\n",
        two_alcoves()
    );
    let composition = composed(&parent, &[("build", BUILD), ("test", SHARDED)]);
    assert!(
        composition
            .ritual()
            .topology()
            .producers
            .iter()
            .any(|producer| producer.producer == "test/shards")
    );
}

#[test]
fn a_parent_acknowledgement_outside_the_contract_is_refused() {
    let label =
        format!("{PARENT}[ritual.acknowledge]\nbuild = {{ unhandled_outcome = [\"skipped\"] }}\n");
    let refusal = refused(&label, &[("build", BUILD)]);
    assert_eq!(
        located(&refusal),
        (
            "invalid_alcove_reference".to_owned(),
            Component::Root,
            "ritual.acknowledge.build.unhandled_outcome".to_owned()
        )
    );
    let kind =
        format!("{PARENT}[ritual.acknowledge]\nbuild = {{ side_branch_per_visit = true }}\n");
    assert_eq!(
        code(&refused(&kind, &[("build", BUILD)])),
        "invalid_alcove_reference"
    );
    let disposition =
        format!("{PARENT}[ritual.acknowledge]\nbuild = {{ unhandled_failure = [\"pass\"] }}\n");
    assert_eq!(
        code(&refused(&disposition, &[("build", BUILD)])),
        "invalid_alcove_reference"
    );
}

/// A parent whose `review` reads the test Alcove's report optionally.
fn reviewing(qualifier: &str, optional: bool) -> String {
    format!(
        "{}[ritual.summon.review]\ncommand = [\"true\"]\nafter = [\"test\"]\ninput = [{{ from = \"test.report\", target = \"/r\", access = \"read\", optional = {optional} }}]\n[ritual.acknowledge]\nreview = {{ timing_dependent_input = [\"{qualifier}\"] }}\n",
        two_alcoves()
    )
}

/// A test fill whose result is one Summon: nothing is fail-fast.
const SINGLE: &str = TEST;

#[test]
fn an_aliased_timing_qualifier_is_checked_against_the_contract() {
    let undeclared = reviewing("test.nothing", true);
    assert_eq!(
        code(&refused(
            &undeclared,
            &[("build", BUILD), ("test", SHARDED)]
        )),
        "invalid_alcove_reference"
    );
    let required = reviewing("test.report", false);
    assert_eq!(
        code(&refused(&required, &[("build", BUILD), ("test", SHARDED)])),
        "invalid_alcove_reference"
    );
}

#[test]
fn a_valid_aliased_timing_qualifier_holds_under_every_fill() {
    let parent = reviewing("test.report", true);
    for test in [SHARDED, SINGLE] {
        composed(&parent, &[("build", BUILD), ("test", test)]);
    }
}

/// [`BUILD`] with a side branch: `upload_log` reads `compile.log` and feeds
/// nothing back.
fn uploading() -> String {
    format!(
        "{BUILD}[ritual.summon.upload_log]\ncommand = [\"true\"]\ninput = [{{ from = \"compile.log\", target = \"/log\", access = \"read\" }}]\n"
    )
    .replace("compile = { unhandled_outcome = [\"fail\"] }\n", "")
}

#[test]
fn a_report_only_composition_creates_has_no_acknowledger_yet() {
    let composition = composed(&looping(""), &[("build", &uploading())]);
    let branch = composition
        .ritual()
        .topology()
        .diagnostics
        .iter()
        .find(|found| {
            found.code == ReportKind::SideBranchPerVisit
                && found.subject == name("build/upload_log")
        })
        .expect("a fill side branch inside the parent loop runs per visit");
    assert!(
        !branch.acknowledged,
        "DEFERRED.md: nothing can acknowledge it, so check --strict fails"
    );
}

#[test]
fn a_stale_plain_parent_acknowledgement_is_still_refused() {
    let parent = format!(
        "{PARENT}[ritual.acknowledge]\nimplement = {{ unhandled_outcome = [\"nothing\"] }}\n"
    );
    let refusal = refused(&parent, &[("build", BUILD)]);
    assert_eq!(
        located(&refusal),
        (
            "admission:StaleAcknowledgement".to_owned(),
            Component::Root,
            "ritual.acknowledge.implement.unhandled_outcome".to_owned()
        )
    );
    for qualifier in ["not a path", "implement.work", "implement.disposition"] {
        let parent = format!(
            "{PARENT}[ritual.acknowledge]\nship = {{ timing_dependent_input = [\"{qualifier}\"] }}\n"
        );
        assert_eq!(
            code(&refused(&parent, &[("build", BUILD)])),
            "admission:StaleAcknowledgement",
            "a qualifier naming no Alcove output is checked as written: {qualifier}"
        );
    }
}
