//! The topology of Rituals the CLI fixtures do not exercise: ordering
//! comparisons, attempts, stdin, Publish, every count-outcome form, coverage
//! gaps, and side branches.

use super::*;
use crate::ValidatedConsumerRitual;

const HEAD: &str = "[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n";
const FILE: &str = "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.f = { path = \"/out/f\", kind = \"file\" }\n";
const JSON: &str = "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.v = { path = \"/out/v.json\", kind = \"json\", shape = { type = \"object\", fields = { n = { type = \"integer\", min = 0, max = 9 } } } }\n";

fn summon(name: &str, body: &str) -> String {
    format!("[ritual.summon.{name}]\ncommand = [\"x\"]\n{body}")
}

fn topology(parts: &[&str]) -> ConsumerTopology {
    topology_of("[\"a\"]", parts)
}

fn topology_of(entries: &str, parts: &[&str]) -> ConsumerTopology {
    let head = HEAD.replace("[\"a\"]", entries);
    let source = format!("{head}{}", parts.concat());
    let value: toml::Value = toml::from_str(&source).unwrap();
    let ritual = ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap();
    ValidatedConsumerRitual::validate(ritual)
        .unwrap_or_else(|refusal| panic!("{refusal:?}"))
        .topology()
        .clone()
}

fn edge(topology: &ConsumerTopology, kind: TopologyEdgeKind) -> &TopologyEdge {
    topology
        .edges
        .iter()
        .find(|edge| edge.kind == kind)
        .unwrap_or_else(|| panic!("no {kind:?} edge in {:?}", topology.edges))
}

fn codes(topology: &ConsumerTopology) -> BTreeSet<TopologyReport> {
    topology
        .diagnostics
        .iter()
        .map(|found| found.code)
        .collect()
}

use std::collections::BTreeSet;

#[test]
fn a_value_comparison_and_an_attempt_are_canonical_records() {
    let topology = topology(&[
        &summon("a", JSON),
        &summon("b", "when = { value = \"a.v.n\", gt = 3 }\n"),
        &summon(
            "c",
            "when = { producer = \"a\", disposition = \"execution_failed\", attempt = { kind = \"exited\", exit_code = 2 } }\n",
        ),
    ]);
    let when: Vec<_> = topology
        .edges
        .iter()
        .filter(|edge| edge.kind == TopologyEdgeKind::When)
        .collect();
    assert_eq!(when.len(), 2);
    let Some(TopologyTest::Value { path, comparison }) = when
        .iter()
        .find(|edge| edge.target == "b")
        .map(|edge| &edge.condition.as_ref().unwrap().test)
    else {
        panic!("{when:?}");
    };
    assert_eq!(path, "a.v.n");
    assert_eq!(
        comparison.to_canonical_bytes(),
        br#"{"operator":"gt","threshold":3}"#
    );
    let Some(TopologyTest::Disposition { attempt, .. }) = when
        .iter()
        .find(|edge| edge.target == "c")
        .map(|edge| &edge.condition.as_ref().unwrap().test)
    else {
        panic!("{when:?}");
    };
    assert!(attempt.is_some());
    let records: Vec<_> = when
        .iter()
        .map(|edge| conditions::record(edge.condition.as_ref().unwrap()).to_canonical_bytes())
        .collect();
    assert!(records.iter().all(|record| !record.is_empty()));
}

#[test]
fn stdin_and_publish_edges_name_what_they_read() {
    let topology = topology(&[
        &summon("a", FILE),
        &summon("b", "stdin = { from = \"a.f\" }\n"),
        "[ritual.summon.p]\npublish = { from = \"a.f\", destination = \"out.txt\" }\n",
    ]);
    assert_eq!(
        edge(&topology, TopologyEdgeKind::Stdin).reads.as_deref(),
        Some("a.f")
    );
    assert_eq!(
        edge(&topology, TopologyEdgeKind::Publish).reads.as_deref(),
        Some("a.f")
    );
}

#[test]
fn every_count_outcome_form_is_spelled_as_authored() {
    let member = "outcomes.ok = { exit = 0 }\noutcomes.bad = { exit = 1 }\n";
    let topology = topology_of(
        "[\"a\", \"b\", \"c\", \"d\"]",
        &[
            &summon("a", member),
            &summon("b", member),
            &summon("c", member),
            &summon("d", member),
            "[ritual.group.g]\nmembers = [\"a\", \"b\"]\nfail-fast = { stop-on = [\"bad\"], tolerate = \"50%\" }\noutcomes.fine = { all = \"ok\" }\noutcomes.halted = \"stopped\"\n",
            "[ritual.group.h]\nmembers = [\"c\", \"d\"]\noutcomes.most = { at-least = 2, of = [\"ok\"] }\noutcomes.some = { any = \"bad\" }\n",
            &summon(
                "e",
                "when = { all = [{ producer = \"g\", outcome = \"fine\" }, { producer = \"h\", outcome = \"most\" }] }\n",
            ),
        ],
    );
    let cohort = &topology.cohorts[0];
    assert_eq!(cohort.kind, TopologyNodeKind::Group);
    assert_eq!(
        cohort.fail_fast.as_ref().unwrap().tolerate,
        TopologyThreshold::Percent("50%".to_owned())
    );
    let forms: Vec<_> = cohort.outcomes.iter().map(|outcome| outcome.form).collect();
    assert_eq!(forms, ["all", "stopped"]);
    let forms: Vec<_> = topology.cohorts[1]
        .outcomes
        .iter()
        .map(|outcome| outcome.form)
        .collect();
    assert_eq!(forms, ["at_least", "any"]);
    assert_eq!(
        topology.cohorts[1].outcomes[0].threshold,
        Some(TopologyThreshold::Count(2))
    );
    // A member that fails leaves `h` matching nothing, so it resolves with
    // no label: its plain `resolved` case.
    assert!(codes(&topology).contains(&TopologyReport::CohortCoverageGap));
    let gate = topology
        .producers
        .iter()
        .find(|producer| producer.producer == "h")
        .unwrap();
    assert!(gate.cases.iter().any(|case| case.name == "resolved"));
    assert!(gate.cases.iter().all(|case| case.name != "contract_failed"));
    let gap = topology
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == TopologyReport::CohortCoverageGap)
        .unwrap();
    assert!(
        gap.message
            .ends_with("so the cohort resolves with no label"),
        "{}",
        gap.message
    );
    assert!(codes(&topology).contains(&TopologyReport::UnhandledOutcome));
}

#[test]
fn a_vacuous_outcome_and_a_fewer_than_count_are_spelled() {
    let topology = topology(&[
        &summon(
            "a",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.items = { path = \"/out/items\", kind = \"collection\" }\n",
        ),
        "[ritual.expansion.each]\ntemplate = \"t\"\ncollection = \"a.items\"\nkey = \"id\"\n",
        &summon(
            "t",
            &format!(
                "input = [{{ from = \"expansion.item\", target = \"/in/item.json\", access = \"read\" }}]\n{JSON}outcomes.ok = {{ exit = 0 }}\n"
            ),
        ),
        "[ritual.gather.all]\nexpansion = \"each\"\nmember-slot = \"v\"\noutcomes.none = \"vacuous\"\noutcomes.few = { fewer-than = 2, of = [\"ok\"] }\noutcomes.many = { at-least = 2, of = [\"ok\"] }\n",
    ]);
    let cohort = &topology.cohorts[0];
    assert_eq!(cohort.kind, TopologyNodeKind::Gather);
    let forms: BTreeSet<_> = cohort.outcomes.iter().map(|outcome| outcome.form).collect();
    assert_eq!(forms, BTreeSet::from(["vacuous", "fewer_than", "at_least"]));
    let roles = &topology
        .nodes
        .iter()
        .find(|node| node.id == "t")
        .unwrap()
        .roles;
    assert_eq!(roles, &[TopologyRole::Template]);
}

/// A site's failure is reported until something admits on it.
#[test]
fn an_expansion_that_can_fail_unhandled_is_reported() {
    let site = [
        summon(
            "a",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.items = { path = \"/out/items\", kind = \"collection\" }\n",
        ),
        "[ritual.expansion.each]\ntemplate = \"t\"\ncollection = \"a.items\"\nkey = \"id\"\n".to_owned(),
        summon(
            "t",
            "input = [{ from = \"expansion.item\", target = \"/in/item.json\", access = \"read\" }]\n",
        ),
    ]
    .concat();
    let reported = |handler: &str| {
        let topology = topology(&[&site, handler]);
        topology.diagnostics.iter().any(|found| {
            found.code == TopologyReport::UnhandledFailure
                && found.subject.to_string().contains("each")
        })
    };
    assert!(reported(""));
    assert!(!reported(&summon(
        "h",
        "when = { producer = \"each\", disposition = \"contract_failed\" }\n"
    )));
}

const LOOP: &str =
    "[ritual.argument.n]\nkind = \"json\"\nshape = { type = \"integer\", min = 1, max = 3 }\n";
const DECIDE: &str = "input = [{ from = \"a.iteration.number\", env = \"N\" }]\noutcomes.more = { exit = 0 }\noutcomes.stop = { exit = 1 }\n";

#[test]
fn a_side_branch_runs_on_every_visit() {
    let topology = topology(&[
        LOOP,
        &summon(
            "a",
            "max_visits = { from = \"invocation.n\" }\nagain = { producer = \"d\", outcome = \"more\" }\n",
        ),
        &summon("d", DECIDE),
        &summon("s", "when = { producer = \"d\", outcome = \"more\" }\n"),
        &summon("z", "when = { producer = \"d\", outcome = \"stop\" }\n"),
    ]);
    assert_eq!(topology.loops[0].side_branches, ["s"]);
    let side = topology.nodes.iter().find(|node| node.id == "s").unwrap();
    assert_eq!(side.roles, [TopologyRole::SideBranch]);
    assert_eq!(
        side.scope.as_ref().map(ToString::to_string).as_deref(),
        Some("a")
    );
    let found: Vec<_> = topology
        .diagnostics
        .iter()
        .filter(|found| found.code == TopologyReport::SideBranchPerVisit)
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].nodes, ["a", "s"]);
}

#[test]
fn a_continuation_only_member_anchored_before_the_decision_runs_on_the_final_visit() {
    let topology = topology_of(
        "[\"b\"]",
        &[
            LOOP,
            &summon(
                "a",
                "max_visits = { from = \"invocation.n\" }\nagain = { producer = \"d\", outcome = \"more\" }\nstate.x = { kind = \"file\", initial = \"b.f\", previous = \"m.f\" }\n",
            ),
            &summon("b", FILE),
            &summon("d", DECIDE),
            &summon(
                "m",
                &format!("{FILE}input = [{{ from = \"a.iteration.number\", env = \"N\" }}]\n"),
            ),
            &summon("z", "when = { producer = \"d\", outcome = \"stop\" }\n"),
        ],
    );
    assert!(
        codes(&topology).contains(&TopologyReport::ContinuationOnlyOnFinalVisit),
        "{:?}",
        topology.diagnostics
    );
}

#[test]
fn one_condition_shared_by_two_alternatives_is_one_edge() {
    let ok = "outcomes.ok = { exit = 0 }\n";
    let topology = topology_of(
        "[\"a\", \"b\"]",
        &[
            &summon("a", ok),
            &summon("b", &format!("{ok}outcomes.bad = {{ exit = 1 }}\n")),
            &summon(
                "e",
                "when = { any = [{ all = [{ producer = \"a\", outcome = \"ok\" }, { producer = \"b\", outcome = \"ok\" }] }, { all = [{ producer = \"a\", outcome = \"ok\" }, { producer = \"b\", outcome = \"bad\" }] }] }\n",
            ),
        ],
    );
    let shared: Vec<_> = topology
        .edges
        .iter()
        .filter(|edge| edge.source == "a" && edge.kind == TopologyEdgeKind::When)
        .collect();
    assert_eq!(shared.len(), 1);
    assert_eq!(shared[0].alternatives, [0, 1]);
}

#[test]
fn coverage_too_large_to_examine_is_reported_unless_it_is_exhaustive() {
    let item = "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.items = { path = \"/out/items\", kind = \"collection\" }\n";
    let template = format!(
        "input = [{{ from = \"expansion.item\", target = \"/in/item.json\", access = \"read\" }}]\n{JSON}outcomes.ok = {{ exit = 0 }}\noutcomes.bad = {{ exit = 1 }}\n"
    );
    let gather = |outcomes: &str| {
        topology(&[
            &summon("a", item),
            "[ritual.expansion.each]\ntemplate = \"t\"\ncollection = \"a.items\"\nkey = \"id\"\n",
            &summon("t", &template),
            &format!("[ritual.gather.all]\nexpansion = \"each\"\nmember-slot = \"v\"\n{outcomes}"),
        ])
    };
    let covering = gather(
        "outcomes.none = \"vacuous\"\noutcomes.fine = { all = \"ok\" }\noutcomes.not = { at-least = 1, of = [\"bad\", { disposition = [\"execution_failed\", \"contract_failed\"] }] }\n",
    );
    assert!(
        codes(&covering).contains(&TopologyReport::CohortCoverageUnexamined),
        "{:?}",
        covering.diagnostics
    );
    let complementary = gather(
        "outcomes.fine = { all = \"ok\" }\noutcomes.not = { fewer-than = \"100%\", of = [\"ok\"] }\n",
    );
    assert!(!codes(&complementary).contains(&TopologyReport::CohortCoverageUnexamined));
}

#[test]
fn a_complementary_pair_under_a_stop_needs_a_stopped_outcome() {
    let member = "outcomes.ok = { exit = 0 }\noutcomes.bad = { exit = 1 }\n";
    let topology = topology_of(
        "[\"a\", \"b\"]",
        &[
            &summon("a", member),
            &summon("b", member),
            "[ritual.group.g]\nmembers = [\"a\", \"b\"]\nfail-fast = { stop-on = [\"bad\"] }\noutcomes.fine = { all = \"ok\" }\noutcomes.not = { fewer-than = \"100%\", of = [\"ok\"] }\n",
            &summon("e", "when = { producer = \"g\", outcome = \"fine\" }\n"),
        ],
    );
    let gate = topology
        .producers
        .iter()
        .find(|producer| producer.producer == "g")
        .unwrap();
    assert!(gate.cases.iter().all(|case| !case.name.is_empty()));
}

#[test]
fn every_keyword_is_distinct() {
    let roles = [
        TopologyRole::CohortGate,
        TopologyRole::ContinuationOnly,
        TopologyRole::ExitConsumer,
        TopologyRole::LeadIn,
        TopologyRole::LoopEntry,
        TopologyRole::Member,
        TopologyRole::RitualEntry,
        TopologyRole::SideBranch,
        TopologyRole::Template,
    ];
    let spelled: BTreeSet<_> = roles.iter().map(|role| role.keyword()).collect();
    assert_eq!(spelled.len(), roles.len());
    let kinds = [
        TopologyEdgeKind::Again,
        TopologyEdgeKind::CohortMember,
        TopologyEdgeKind::Collection,
        TopologyEdgeKind::Exhaustion,
        TopologyEdgeKind::Gather,
        TopologyEdgeKind::GuardedInput,
        TopologyEdgeKind::Initial,
        TopologyEdgeKind::Input,
        TopologyEdgeKind::InputGuard,
        TopologyEdgeKind::OptionalInput,
        TopologyEdgeKind::Previous,
        TopologyEdgeKind::PreviousVisitInput,
        TopologyEdgeKind::Publish,
        TopologyEdgeKind::Stdin,
        TopologyEdgeKind::Template,
        TopologyEdgeKind::When,
    ];
    let spelled: BTreeSet<_> = kinds.iter().map(|kind| kind.keyword()).collect();
    assert_eq!(spelled.len(), kinds.len());
    let nodes = [
        TopologyNodeKind::Summon,
        TopologyNodeKind::Group,
        TopologyNodeKind::Site,
        TopologyNodeKind::Gather,
        TopologyNodeKind::Exhaustion,
    ];
    let spelled: BTreeSet<_> = nodes.iter().map(|kind| kind.keyword()).collect();
    assert_eq!(spelled.len(), nodes.len());
}

#[test]
fn an_exit_admitted_on_two_loop_members_lists_both_anchors_in_order() {
    let topology = topology(&[
        "[ritual.argument.n]\nkind = \"json\"\nshape = { type = \"integer\", min = 1, max = 3 }\n",
        &summon(
            "a",
            "max_visits = { from = \"invocation.n\" }\nagain = { all = [{ producer = \"b\", outcome = \"retry\" }, { producer = \"d\", outcome = \"retry\" }] }\n",
        ),
        &summon(
            "d",
            "after = [\"a\"]\noutcomes.done = { exit = 0 }\noutcomes.retry = { exit = 75 }\n",
        ),
        &summon(
            "b",
            "after = [\"a\"]\noutcomes.done = { exit = 0 }\noutcomes.retry = { exit = 75 }\n",
        ),
        &summon(
            "c",
            "when = { all = [{ producer = \"b\", outcome = \"done\" }, { producer = \"d\", outcome = \"done\" }] }\n",
        ),
    ]);
    let looped = &topology.loops[0];
    let exit = looped
        .exits
        .iter()
        .find(|exit| exit.claimant == "c")
        .unwrap_or_else(|| panic!("{:?}", looped.exits));
    let anchors: Vec<_> = exit
        .anchors
        .iter()
        .map(|anchor| anchor.node.as_str())
        .collect();
    assert_eq!(anchors, ["b", "d"]);
}

/// Validation of `parts`, refusal included.
fn validated(
    entries: &str,
    parts: &[&str],
) -> Result<ValidatedConsumerRitual, crate::ConsumerRefusal> {
    let head = HEAD.replace("[\"a\"]", entries);
    let source = format!("{head}{}", parts.concat());
    let value: toml::Value = toml::from_str(&source).unwrap();
    ValidatedConsumerRitual::validate(
        ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap(),
    )
}

const FEATURE_LOOP: &str = include_str!("../../../../examples/feature-loop/ritual.toml");

/// The shipped feature loop without its own acknowledgements, with
/// `acknowledge` instead.
fn feature_loop(acknowledge: &str) -> Result<ValidatedConsumerRitual, crate::ConsumerRefusal> {
    let (unacknowledged, _) = FEATURE_LOOP
        .split_once("[ritual.acknowledge]")
        .expect("the example acknowledges its reports");
    let value: toml::Value = toml::from_str(&format!("{unacknowledged}{acknowledge}")).unwrap();
    ValidatedConsumerRitual::validate(
        ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap(),
    )
}

/// The `[ritual.acknowledge]` text that names every report of `topology`
/// by its own subject.
fn acknowledging(topology: &ConsumerTopology) -> String {
    use std::fmt::Write as _;
    let mut by_node: BTreeMap<String, BTreeMap<&str, Vec<String>>> = BTreeMap::new();
    for found in &topology.diagnostics {
        let value = match &found.qualifier {
            giwri_grammar::ReportQualifier::Whole => "true".to_owned(),
            giwri_grammar::ReportQualifier::Named(name) => format!("\"{name}\""),
        };
        by_node
            .entry(found.subject.to_string())
            .or_default()
            .entry(found.code.keyword())
            .or_default()
            .push(value);
    }
    let mut text = String::new();
    for (node, codes) in by_node {
        let _ = writeln!(text, "[ritual.acknowledge.{node}]");
        for (code, values) in codes {
            if values == ["true"] {
                let _ = writeln!(text, "{code} = true");
            } else {
                let _ = writeln!(text, "{code} = [{}]", values.join(", "));
            }
        }
    }
    text
}

/// Rituals that between them, with the feature loop, carry every report
/// kind, each with its entries.
fn reporting_rituals() -> Vec<(&'static str, Vec<String>)> {
    let member = "outcomes.ok = { exit = 0 }\noutcomes.bad = { exit = 1 }\n";
    let counted = [
        &summon("a", member) as &str,
        &summon("b", member),
        &summon("c", member),
        &summon("d", member),
        "[ritual.group.g]\nmembers = [\"a\", \"b\"]\nfail-fast = { stop-on = [\"bad\"], tolerate = \"50%\" }\noutcomes.fine = { all = \"ok\" }\noutcomes.halted = \"stopped\"\n",
        "[ritual.group.h]\nmembers = [\"c\", \"d\"]\noutcomes.most = { at-least = 2, of = [\"ok\"] }\noutcomes.some = { any = \"bad\" }\n",
        &summon(
            "e",
            "when = { all = [{ producer = \"g\", outcome = \"fine\" }, { producer = \"h\", outcome = \"most\" }] }\n",
        ),
    ]
    .map(ToOwned::to_owned);
    let side = [
        LOOP.to_owned(),
        summon(
            "a",
            "max_visits = { from = \"invocation.n\" }\nagain = { producer = \"d\", outcome = \"more\" }\n",
        ),
        summon("d", DECIDE),
        summon("s", "when = { producer = \"d\", outcome = \"more\" }\n"),
        summon("z", "when = { producer = \"d\", outcome = \"stop\" }\n"),
    ];
    let continuation = [
        LOOP.to_owned(),
        summon(
            "a",
            "max_visits = { from = \"invocation.n\" }\nagain = { producer = \"d\", outcome = \"more\" }\nstate.x = { kind = \"file\", initial = \"b.f\", previous = \"m.f\" }\n",
        ),
        summon("b", FILE),
        summon("d", DECIDE),
        summon(
            "m",
            &format!("{FILE}input = [{{ from = \"a.iteration.number\", env = \"N\" }}]\n"),
        ),
        summon("z", "when = { producer = \"d\", outcome = \"stop\" }\n"),
    ];
    let item = "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.items = { path = \"/out/items\", kind = \"collection\" }\n";
    let template = format!(
        "input = [{{ from = \"expansion.item\", target = \"/in/item.json\", access = \"read\" }}]\n{JSON}outcomes.ok = {{ exit = 0 }}\noutcomes.bad = {{ exit = 1 }}\n"
    );
    let gathered = [
        summon("a", item),
        "[ritual.expansion.each]\ntemplate = \"t\"\ncollection = \"a.items\"\nkey = \"id\"\n".to_owned(),
        summon("t", &template),
        "[ritual.gather.all]\nexpansion = \"each\"\nmember-slot = \"v\"\noutcomes.none = \"vacuous\"\noutcomes.fine = { all = \"ok\" }\noutcomes.not = { at-least = 1, of = [\"bad\", { disposition = [\"execution_failed\", \"contract_failed\"] }] }\n".to_owned(),
    ];
    let networked = [NETWORK.to_owned(), summon("a", "runtime = \"net\"\n")];
    vec![
        ("[\"a\"]", networked.to_vec()),
        ("[\"a\", \"b\", \"c\", \"d\"]", counted.to_vec()),
        ("[\"a\"]", side.to_vec()),
        ("[\"b\"]", continuation.to_vec()),
        ("[\"a\"]", gathered.to_vec()),
    ]
}

const NETWORK: &str = "[ritual.runtime.net]\ncapabilities = [\"network\"]\n";

/// A step that reaches the network cannot be replayed after an
/// interruption unless its author says it can, so silence is reported, and
/// either answer ends it.
#[test]
fn a_networked_summon_that_states_no_ambiguous_retry_is_reported() {
    let reports = |ritual: ValidatedConsumerRitual| {
        ritual
            .topology()
            .diagnostics
            .iter()
            .filter(|found| found.code == TopologyReport::UnstatedAmbiguousRetry)
            .map(|found| (found.location.clone(), found.message.clone()))
            .collect::<Vec<_>>()
    };
    let one = |body: &str| reports(validated("[\"a\"]", &[NETWORK, &summon("a", body)]).unwrap());
    assert_eq!(
        one("runtime = \"net\"\n"),
        [(
            "ritual.summon.a".to_owned(),
            "'a' may reach the network and does not say whether running it twice is safe, so a run interrupted while it works cannot be resumed; declare ambiguous_retry = \"safe\", or \"unsafe\" to keep it so".to_owned()
        )]
    );
    for stated in ["safe", "unsafe"] {
        let body = format!("runtime = \"net\"\nambiguous_retry = \"{stated}\"\n");
        assert_eq!(one(&body), [], "{stated}");
    }
    assert_eq!(one(""), [], "offline");

    // The default Runtime grants it too, and a boundary Summon has none.
    let text = "name = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"net\"\n[runtime.net]\ncapabilities = [\"network\"]\n[summon.a]\ncapture = { source = \"src/\" }\nslots.t = { kind = \"tree\" }\n[summon.b]\ncommand = [\"x\"]\nafter = [\"a\"]\n";
    let value: toml::Value = toml::from_str(text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    let found = reports(ValidatedConsumerRitual::validate(ritual).unwrap());
    assert_eq!(
        found.iter().map(|(at, _)| at.as_str()).collect::<Vec<_>>(),
        ["ritual.summon.b"]
    );
}

/// Every report kind occurs in one of these Rituals, and each Ritual that
/// acknowledges every report by its own subject has none unacknowledged,
/// with the same plan and the same reports otherwise.
#[test]
fn every_report_is_acknowledged_by_its_own_subject() {
    let mut seen = BTreeSet::new();
    let check = |plain: ValidatedConsumerRitual,
                 acknowledged: &dyn Fn(&str) -> ValidatedConsumerRitual,
                 seen: &mut BTreeSet<TopologyReport>| {
        assert!(
            plain
                .topology()
                .diagnostics
                .iter()
                .all(|found| !found.acknowledged)
        );
        seen.extend(codes(plain.topology()));
        let all = acknowledged(&acknowledging(plain.topology()));
        assert!(
            all.topology()
                .diagnostics
                .iter()
                .all(|found| found.acknowledged),
            "{:?}",
            all.topology().diagnostics
        );
        assert_eq!(all.execution_plan(), plain.execution_plan());
        let unmarked: Vec<_> = all
            .topology()
            .diagnostics
            .iter()
            .cloned()
            .map(|found| TopologyDiagnostic {
                acknowledged: false,
                ..found
            })
            .collect();
        assert_eq!(unmarked, plain.topology().diagnostics);
    };
    for (entries, parts) in reporting_rituals() {
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        check(
            validated(entries, &parts).unwrap(),
            &|acknowledge| {
                let mut with = parts.clone();
                with.push(acknowledge);
                validated(entries, &with).unwrap()
            },
            &mut seen,
        );
    }
    check(
        feature_loop("").unwrap(),
        &|acknowledge| feature_loop(acknowledge).unwrap(),
        &mut seen,
    );
    assert_eq!(seen, BTreeSet::from(TopologyReport::ALL));
}

/// A report names its node and, within it, what the acknowledgement must
/// name: the disposition or label, the reference an input reads, or
/// nothing.
#[test]
fn a_report_names_its_subject_as_authored() {
    let plain = feature_loop("").unwrap();
    let subjects: BTreeSet<(
        TopologyReport,
        String,
        giwri_grammar::ReportQualifier,
        String,
    )> = plain
        .topology()
        .diagnostics
        .iter()
        .map(|found| {
            (
                found.code,
                found.subject.to_string(),
                found.qualifier.clone(),
                found.location.clone(),
            )
        })
        .collect();
    for expected in [
        (
            TopologyReport::TimingDependentInput,
            "escalate",
            giwri_grammar::ReportQualifier::Named("unit_tests.report".to_owned()),
            "ritual.summon.escalate.input",
        ),
        (
            TopologyReport::UnhandledExhaustion,
            "prep",
            giwri_grammar::ReportQualifier::Whole,
            "ritual.summon.prep.max_visits",
        ),
        (
            TopologyReport::UnhandledFailure,
            "deliver",
            giwri_grammar::ReportQualifier::Named("execution_failed".to_owned()),
            "ritual.summon.deliver",
        ),
    ] {
        let expected = (
            expected.0,
            expected.1.to_owned(),
            expected.2,
            expected.3.to_owned(),
        );
        assert!(subjects.contains(&expected), "{expected:?} in {subjects:?}");
    }
}

/// An acknowledgement that names no report is refused where it is written,
/// whether it never named one or the report it named went away.
#[test]
fn an_acknowledgement_naming_no_report_is_refused() {
    let refused = |parts: &[&str], location: &str, names: &str| {
        let refusal = validated("[\"a\"]", parts).expect_err("the acknowledgement is stale");
        assert_eq!(
            refusal.code(),
            crate::ConsumerRefusalCode::StaleAcknowledgement
        );
        assert_eq!(refusal.location(), location);
        assert!(refusal.message().contains(names), "{}", refusal.message());
    };
    let a = summon("a", "");
    refused(
        &[
            &a,
            "[ritual.acknowledge.a]\nunhandled_failure = [\"contract_failed\"]\n",
        ],
        "ritual.acknowledge.a.unhandled_failure",
        "'a' has no unhandled_failure report for 'contract_failed'",
    );
    refused(
        &[&a, "[ritual.acknowledge.a]\nunhandled_exhaustion = true\n"],
        "ritual.acknowledge.a.unhandled_exhaustion",
        "'a' has no unhandled_exhaustion report,",
    );
    refused(
        &[
            &a,
            "[ritual.acknowledge.a]\ntiming_dependent_input = [\"b.f\"]\n",
        ],
        "ritual.acknowledge.a.timing_dependent_input",
        "'a' has no timing_dependent_input report for 'b.f'",
    );
    refused(
        &[
            &a,
            "[ritual.acknowledge.nobody]\nunhandled_failure = [\"execution_failed\"]\n",
        ],
        "ritual.acknowledge.nobody.unhandled_failure",
        "'nobody' has no unhandled_failure report",
    );
    // Accepted while nothing handles the failure; refused once something does.
    let acknowledged = "[ritual.acknowledge.a]\nunhandled_failure = [\"execution_failed\"]\n";
    validated("[\"a\"]", &[&a, acknowledged]).expect("the failure is unhandled");
    refused(
        &[
            &a,
            &summon(
                "h",
                "when = { producer = \"a\", disposition = \"execution_failed\" }\n",
            ),
            "[ritual.acknowledge.h]\nunhandled_failure = [\"execution_failed\"]\n",
            acknowledged,
        ],
        "ritual.acknowledge.a.unhandled_failure",
        "'a' has no unhandled_failure report for 'execution_failed'",
    );
}

/// Two deliveries of one reference are one timing dependence: one name
/// acknowledges both reports.
#[test]
fn one_name_acknowledges_every_delivery_of_a_timing_dependent_read() {
    let (unacknowledged, _) = FEATURE_LOOP.split_once("[ritual.acknowledge]").unwrap();
    let twice = unacknowledged.replace(
        "  { from = \"unit_tests.report\", target = \"/in/unit.txt\", access = \"read\", optional = true },\n",
        "  { from = \"unit_tests.report\", target = \"/in/unit.txt\", access = \"read\", optional = true },\n  { from = \"unit_tests.report\", target = \"/in/unit-again.txt\", access = \"read\", optional = true },\n",
    );
    assert_ne!(twice, unacknowledged);
    let value: toml::Value = toml::from_str(&format!(
        "{twice}[ritual.acknowledge.escalate]\ntiming_dependent_input = [\"unit_tests.report\"]\n"
    ))
    .unwrap();
    let validated = ValidatedConsumerRitual::validate(
        ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap(),
    )
    .unwrap();
    let unit: Vec<bool> = validated
        .topology()
        .diagnostics
        .iter()
        .filter(|found| {
            found.subject.as_str() == "escalate"
                && found.qualifier
                    == giwri_grammar::ReportQualifier::Named("unit_tests.report".to_owned())
        })
        .map(|found| found.acknowledged)
        .collect();
    assert_eq!(unit, [true, true]);
}
