//! The run tree over hand-built overlays: every outcome here has a name that
//! means nothing, so a symbol or color chosen from an authored name shows up
//! as a wrong tree.

use super::{listed, render, unreadable};
use crate::execute::PresentationPolicy;
use giwri_protocol::{RuntimeOverlay, StaticTopology};
use serde_json::{Value, json};

const PLAIN: PresentationPolicy = PresentationPolicy::PLAIN;
const UNICODE: PresentationPolicy = PresentationPolicy::styled(false, true);
const COLOR: PresentationPolicy = PresentationPolicy::styled(true, true);

/// A static document of `nodes` (`(id, kind)`) and forward `edges`; the last
/// edge list is of back edges.
fn topology(nodes: &[(&str, &str)], edges: &[(&str, &str)], back: &[(&str, &str)]) -> Value {
    let edge = |back_edge: bool| move |(source, target): &(&str, &str)| json!({ "source": source, "target": target, "kind": "when", "back_edge": back_edge });
    json!({
        "topology_schema": 1,
        "normalized_definition": "normalized-definition:b3:00",
        "giwri_schema": "0.6.0",
        "ritual": "demo",
        "nodes": nodes.iter().map(|(id, kind)| json!({
            "id": id, "kind": kind, "scope": null, "roles": [], "alternatives": [],
        })).collect::<Vec<_>>(),
        "edges": edges.iter().map(edge(false)).chain(back.iter().map(edge(true))).collect::<Vec<_>>(),
        "loops": [], "cohorts": [], "claimants": [], "diagnostics": [],
        "ceilings": {
            "activations": { "total": 1, "limit": 1, "nodes": [] },
            "loop_depth": { "deepest": 1, "limit": 1 },
            "expansion_population": { "limit": 1 },
        },
    })
}

/// A settled Activation named by its place, `node@scope`.
fn settled(node: &str, scope: &str, disposition: &str, outcomes: &[&str]) -> Value {
    let mut result = json!({ "fate": "fate", "disposition": disposition });
    if !outcomes.is_empty() {
        result["outcomes"] = json!(outcomes);
    }
    let mut activation = unsettled(node, scope, "settled");
    activation["result"] = result;
    activation
}

fn unsettled(node: &str, scope: &str, state: &str) -> Value {
    json!({
        "activation": format!("{node}@{scope}"),
        "node": node,
        "scope": scope,
        "state": state,
        "admission": { "decision": "d", "kind": "when", "scope": scope, "anchors": [] },
    })
}

/// `activation`, admitted as a loop's next visit on `facts` (`(fact, of)`).
fn again(mut activation: Value, facts: &[(&str, &str)]) -> Value {
    activation["admission"]["kind"] = json!("again");
    activation["admission"]["evidence"] = facts
        .iter()
        .map(|(fact, of)| json!({ "fact": { "fact": fact, "of": of } }))
        .collect();
    activation
}

fn member(mut activation: Value, group: &str, result: Option<&str>) -> Value {
    activation["admission"]["group"] = json!({ "group": group, "result": result });
    activation
}

fn cohort(group: &str, scope: &str, outcomes: &[&str], stop: Option<&str>) -> Value {
    json!({
        "result": format!("{group}@{scope}"),
        "group": group,
        "scope": scope,
        "outcomes": outcomes,
        "members": [],
        "stop": stop,
    })
}

/// A visit of `entry` at `path`, whose parent is the path's own prefix.
fn visit(path: &str, budget: u32, exhausted: bool) -> Value {
    let (parent, step) = path
        .rsplit_once('/')
        .map_or((None, path), |(parent, step)| (Some(parent), step));
    let (entry, ordinal) = step.split_once('#').unwrap();
    json!({
        "path": path,
        "visit": format!("visit {path}"),
        "entry": entry,
        "ordinal": ordinal.parse::<u32>().unwrap(),
        "parent": parent,
        "budget": budget,
        "exhaustion": exhausted.then(|| format!("exhaustion of {path}")),
    })
}

fn branch(visits: &[Value], activations: &[Value], cohorts: &[Value]) -> Value {
    json!({
        "leaf_continuation": "execution_continuation:1",
        "quiescent": false,
        "visits": visits,
        "claimants": [claimant("waiting")],
        "activations": activations,
        "cohorts": cohorts,
        "stops": [],
        "leaves": [],
        "unclaimed": [],
    })
}

fn claimant(class: &str) -> Value {
    json!({ "summon": "later", "kind": "when", "scope": "", "class": class })
}

/// `branch`, ended with `leaves` (`(node, scope, class)`).
fn ended(mut branch: Value, leaves: &[(&str, &str, &str)]) -> Value {
    branch["quiescent"] = json!(true);
    branch["claimants"] = json!([]);
    branch["leaves"] = leaves
        .iter()
        .map(|(node, scope, class)| json!({ "fact": "f", "node": node, "scope": scope, "class": class }))
        .collect();
    branch
}

fn overlay(branches: &[Value]) -> RuntimeOverlay {
    serde_json::from_value(json!({
        "overlay_schema": 1,
        "graph_instance": "graph_instance:1",
        "snapshot": "s",
        "definition_text": "d",
        "normalized_definition": "n",
        "branches": branches,
    }))
    .unwrap()
}

fn drawn(topology: &Value, branches: &[Value], policy: PresentationPolicy) -> String {
    let topology: StaticTopology = serde_json::from_value(topology.clone()).unwrap();
    render(&topology, &overlay(branches), policy)
}

/// The one-line form `status` and `list runs` show for the same run.
fn listed_line(topology: &Value, branches: &[Value], policy: PresentationPolicy) -> String {
    let topology: StaticTopology = serde_json::from_value(topology.clone()).unwrap();
    listed(&topology, &overlay(branches), policy)
}

/// The loop of the README's Ritual, with its outcomes renamed to nonsense.
fn looping() -> (Value, Value) {
    let topology = topology(
        &[
            ("banana", "summon"),
            ("checks", "group"),
            ("lint", "summon"),
            ("start", "summon"),
            ("write", "summon"),
        ],
        &[
            ("start", "write"),
            ("write", "lint"),
            ("write", "banana"),
            ("lint", "checks"),
            ("banana", "checks"),
        ],
        &[("checks", "start")],
    );
    let first = Some("checks@start#1");
    let second = Some("checks@start#2");
    let branch = branch(
        &[
            visit("start#1", 5, false),
            visit("start#2", 5, false),
            visit("start#3", 5, false),
        ],
        &[
            settled("start", "start#1", "resolved", &[]),
            settled("write", "start#1", "resolved", &[]),
            member(
                settled("lint", "start#1", "resolved", &["pass"]),
                "checks",
                first,
            ),
            member(
                settled("banana", "start#1", "cancelled", &[]),
                "checks",
                first,
            ),
            again(
                settled("start", "start#2", "resolved", &[]),
                &[("checks@start#1", "checks")],
            ),
            member(
                settled("lint", "start#2", "resolved", &["plum"]),
                "checks",
                second,
            ),
            again(
                settled("start", "start#3", "resolved", &[]),
                &[("checks@start#2", "checks")],
            ),
            settled("write", "start#3", "resolved", &["fail"]),
            member(
                settled("lint", "start#3", "resolved", &["plum"]),
                "checks",
                None,
            ),
            member(unsettled("banana", "start#3", "active"), "checks", None),
        ],
        &[
            cohort("checks", "start#1", &["kiwi"], Some("group_stop:1")),
            cohort("checks", "start#2", &["kiwi"], None),
        ],
    );
    (topology, branch)
}

/// Finished visits fold to what sent the loop round; the current one is open,
/// in dataflow order, with a group's members beneath it. The symbols follow
/// dispositions and admissions: `fail` finished normally, and `pass` sent the
/// loop round.
#[test]
fn a_loop_folds_its_finished_visits_and_opens_its_current_one() {
    let (topology, branch) = looping();
    assert_eq!(
        drawn(&topology, &[branch], UNICODE),
        "\
demo  ● in progress

start  3 of 5
├ 1  ↻ checks: kiwi  (banana cancelled, lint: pass)
├ 2  ↻ checks: kiwi  (lint: plum)
└ 3
  ├ ✓ start
  ├ ✓ write: fail
  └ checks
    ├ ● banana  in progress
    └ ✓ lint: plum"
    );
}

/// More than one attempt is counted: on a step that has not settled against
/// what its policy permits, and on a settled one after how it ended.
#[test]
fn a_retried_step_counts_its_attempts() {
    let tried = |mut activation: Value, made: u32, permitted: Option<u32>| {
        activation["attempts"] = json!({ "made": made, "permitted": permitted });
        activation
    };
    let nodes = ["a", "b", "c", "d", "e", "f"].map(|node| (node, "summon"));
    let branch = branch(
        &[],
        &[
            tried(unsettled("a", "", "active"), 2, Some(3)),
            tried(unsettled("b", "", "active"), 2, None),
            tried(unsettled("c", "", "active"), 4, Some(3)),
            tried(settled("d", "", "resolved", &["pear"]), 3, Some(3)),
            tried(settled("e", "", "execution_failed", &[]), 3, Some(3)),
            tried(unsettled("f", "", "held"), 2, Some(3)),
        ],
        &[],
    );
    assert_eq!(
        drawn(&topology(&nodes, &[], &[]), &[branch], PLAIN),
        "\
demo  * in progress

* a  in progress, try 2 of 3
* b  in progress, try 2
* c  in progress, try 4
+ d: pear  3 tries
x e  execution_failed, 3 tries
* f  running or interrupted, try 2 of 3"
    );
}

fn reused(mut activation: Value) -> Value {
    activation["reused_from"] = json!("activation_resolution:1");
    activation
}

/// A step answered from an earlier result says so beside its outcomes and
/// keeps its mark; members that were fold apart from those that ran; and each
/// branch counts its own, after its unsuccessful ends.
#[test]
fn a_reused_step_says_so_and_each_branch_counts_them() {
    let mapped = |key: &str| {
        let mut member = settled("each", "", "resolved", &[]);
        member["member"] = json!({
            "expansion": "expansion_instance:1", "occurrence": key, "key": key,
        });
        member
    };
    let mut first = ended(
        branch(
            &[],
            &[
                reused(settled("a", "", "resolved", &["pear"])),
                settled("b", "", "execution_failed", &[]),
                reused(mapped("k0")),
                mapped("k1"),
                reused(mapped("k2")),
            ],
            &[],
        ),
        &[("a", "", "success"), ("b", "", "failure")],
    );
    first["expansions"] = json!([{
        "expansion": "expansion_instance:1", "site": "sites", "scope": "",
        "producer": { "fact": "activation:0", "of": "split" },
        "disposition": "resolved", "members": ["k0", "k1", "k2"],
    }]);
    first["reused"] = json!({ "steps": 3, "of": 5 });
    let nodes = [
        ("a", "summon"),
        ("b", "summon"),
        ("each", "summon"),
        ("sites", "expansion"),
    ];
    let topology = topology(&nodes, &[], &[]);
    let tree = "

+ a: pear  reused
x b  execution_failed
sites  3 members
|- + each  reused  (2: k0, k2)
`- + each  (1: k1)

x failure: b

3 of 5 steps reused earlier results";
    let one = drawn(&topology, &[first.clone()], PLAIN);
    assert!(one.ends_with(tree), "{one}");
    assert!(
        !listed_line(&topology, &[first.clone()], PLAIN).contains("reused"),
        "a listed run keeps its one line"
    );
    let colored = drawn(&topology, &[first.clone()], COLOR);
    assert!(
        colored.contains("\u{1b}[32m✓\u{1b}[0m a: pear  \u{1b}[2mreused\u{1b}[0m"),
        "{colored:?}"
    );
    let ran = branch(&[], &[settled("a", "", "resolved", &[])], &[]);
    let both = drawn(&topology, &[first, ran], PLAIN);
    assert_eq!(both.matches(" steps reused ").count(), 1, "{both}");
    assert!(both.ends_with("\n\n+ a"), "{both}");
}

/// Without Unicode every line still says the same thing in ASCII.
#[test]
fn a_plain_tree_is_ascii_and_uncolored() {
    let (topology, branch) = looping();
    let text = drawn(&topology, &[branch], PLAIN);
    assert!(text.is_ascii(), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
    assert_eq!(
        text,
        "\
demo  * in progress

start  3 of 5
|- 1  <- checks: kiwi  (banana cancelled, lint: pass)
|- 2  <- checks: kiwi  (lint: plum)
`- 3
  |- + start
  |- + write: fail
  `- checks
    |- * banana  in progress
    `- + lint: plum"
    );
}

/// Color marks state and never an authored name: green for a normal finish,
/// yellow for what is live or went round again, dim for the rest.
#[test]
fn color_follows_recorded_state_and_never_an_authored_name() {
    let (topology, branch) = looping();
    let text = drawn(&topology, &[branch], COLOR);
    for expected in [
        "\u{1b}[1mdemo\u{1b}[0m  \u{1b}[33m● in progress\u{1b}[0m",
        "\u{1b}[33m↻\u{1b}[0m checks: kiwi",
        "\u{1b}[2m(banana cancelled, lint: pass)\u{1b}[0m",
        "\u{1b}[32m✓\u{1b}[0m write: fail",
        "\u{1b}[33m●\u{1b}[0m banana",
    ] {
        assert!(text.contains(expected), "{expected:?} in {text:?}");
    }
    assert!(!text.contains("\u{1b}[31m"), "nothing broke: {text:?}");
}

/// Consecutive visits that went round for the same reason share one line,
/// and loops nest: a folded outer visit says how often its inner loop ran,
/// and the open one opens its inner loop's current visit.
#[test]
fn nested_loops_nest_and_equal_visits_merge() {
    let topology = topology(
        &[
            ("inner", "summon"),
            ("judge", "summon"),
            ("outer", "summon"),
        ],
        &[("outer", "inner"), ("inner", "judge")],
        &[("inner", "inner"), ("judge", "outer")],
    );
    let inner = |path: &str, sent_by: Option<&str>| {
        let run = settled("inner", path, "resolved", &["pear"]);
        match sent_by {
            Some(fact) => again(run, &[(fact, "inner")]),
            None => run,
        }
    };
    let branch = branch(
        &[
            visit("outer#1", 3, false),
            visit("outer#1/inner#1", 4, false),
            visit("outer#1/inner#2", 4, true),
            visit("outer#2", 3, false),
            visit("outer#2/inner#1", 4, false),
            visit("outer#2/inner#2", 4, false),
            visit("outer#2/inner#3", 4, false),
        ],
        &[
            settled("outer", "outer#1", "resolved", &[]),
            inner("outer#1/inner#1", None),
            inner("outer#1/inner#2", Some("inner@outer#1/inner#1")),
            settled("judge", "outer#1", "resolved", &["fig"]),
            again(
                settled("outer", "outer#2", "resolved", &[]),
                &[("judge@outer#1", "judge")],
            ),
            inner("outer#2/inner#1", None),
            inner("outer#2/inner#2", Some("inner@outer#2/inner#1")),
            again(
                unsettled("inner", "outer#2/inner#3", "active"),
                &[("inner@outer#2/inner#2", "inner")],
            ),
        ],
        &[],
    );
    assert_eq!(
        drawn(&topology, &[branch], UNICODE),
        "\
demo  ● in progress

outer  2 of 3
├ 1  ↻ judge: fig  (inner ran 2 times)
└ 2
  ├ ✓ outer
  └ inner  3 of 4
    ├ 1–2  ↻ inner: pear
    └ 3
      └ ● inner  in progress"
    );
}

/// A loop sent round by an exhausted inner loop, by a result with no
/// outcome, and by a decision that read no result at all, each said plainly.
#[test]
fn a_visit_names_whatever_sent_the_loop_round() {
    let topology = topology(&[("inner", "summon"), ("outer", "summon")], &[], &[]);
    let branch = branch(
        &[
            visit("outer#1", 4, false),
            visit("outer#1/inner#1", 1, true),
            visit("outer#2", 4, false),
            visit("outer#3", 4, false),
            visit("outer#4", 4, true),
        ],
        &[
            settled("outer", "outer#1", "resolved", &[]),
            again(
                settled("outer", "outer#2", "execution_failed", &[]),
                &[("exhaustion of outer#1/inner#1", "inner")],
            ),
            again(
                settled("outer", "outer#3", "resolved", &[]),
                &[("outer@outer#2", "outer"), ("elsewhere", "other")],
            ),
            again(settled("outer", "outer#4", "resolved", &[]), &[]),
        ],
        &[],
    );
    assert_eq!(
        drawn(&topology, &[branch], UNICODE),
        "\
demo  ● in progress

outer  4 of 4
├ 1  ↻ inner exhausted  (inner ran 1 time)
├ 2  ↻ outer execution_failed, other
├ 3  ↻ continued
└ 4  exhausted
  └ ✓ outer"
    );
}

/// Each disposition has its own symbol, and any but a normal finish is
/// spelled out as well.
#[test]
fn every_disposition_is_told_apart() {
    let topology = topology(
        &[
            ("a", "summon"),
            ("b", "summon"),
            ("c", "summon"),
            ("d", "summon"),
            ("e", "summon"),
            ("f", "summon"),
            ("g", "summon"),
        ],
        &[],
        &[],
    );
    let branch = branch(
        &[],
        &[
            settled("a", "", "resolved", &["x", "y"]),
            settled("b", "", "cancelled", &[]),
            settled("c", "", "execution_failed", &[]),
            settled("d", "", "contract_failed", &[]),
            settled("e", "", "abandoned", &[]),
            settled("f", "", "publish_ambiguous", &[]),
            unsettled("g", "", "held"),
        ],
        &[],
    );
    assert_eq!(
        drawn(&topology, std::slice::from_ref(&branch), UNICODE),
        "\
demo  ● in progress

✓ a: x, y
⊘ b  cancelled
✗ c  execution_failed
✗ d  contract_failed
✗ e  abandoned
? f  publish_ambiguous
● g  running or interrupted"
    );
    let text = drawn(&topology, &[branch], COLOR);
    assert!(text.contains("\u{1b}[31m✗\u{1b}[0m c"), "{text:?}");
    assert!(text.contains("\u{1b}[2m⊘\u{1b}[0m b"), "{text:?}");
}

/// The headline says how the run stands, and every end that is not a success
/// is named beneath the tree, wherever a folded visit would hide it.
#[test]
fn the_headline_and_the_unsuccessful_ends_say_how_the_run_ended() {
    let topology = topology(&[("a", "summon"), ("b", "summon")], &[("a", "b")], &[]);
    let run = || branch(&[], &[settled("a", "", "resolved", &[])], &[]);
    let headline = |branch: Value| {
        let text = drawn(&topology, &[branch], UNICODE);
        text.lines().next().unwrap().to_owned()
    };
    assert_eq!(
        headline(ended(run(), &[("a", "", "success")])),
        "demo  ✓ succeeded"
    );
    assert_eq!(
        headline(ended(run(), &[("a", "", "failure")])),
        "demo  ✗ failed: 0 of 1 end succeeded"
    );
    assert_eq!(
        headline(ended(run(), &[("a", "", "success"), ("b", "", "failure")])),
        "demo  ✗ partly succeeded: 1 of 2 ends"
    );
    let mut handled = ended(run(), &[("b", "", "success")]);
    handled["went_wrong"] = json!({
        "steps": [{ "node": "a", "scope": "", "disposition": "execution_failed", "exit_code": 2 }],
    });
    assert_eq!(headline(handled), "demo  ✗ finished: a failed (exit 2)");
    assert_eq!(headline(ended(run(), &[])), "demo  ? unfinished");
    let mut held = run();
    held["quiescent"] = json!(true);
    held["claimants"] = json!([claimant("held")]);
    assert_eq!(headline(held), "demo  ● running or interrupted");

    let mut finished = ended(
        run(),
        &[
            ("a", "", "success"),
            ("a", "", "exhausted"),
            ("b", "loop#2", "blocked"),
            ("b", "", "failure"),
        ],
    );
    finished["leaves"][2]["stranded_by"] = json!("c");
    finished["leaves"][3]["unsatisfied"] = json!(["c:b.slot"]);
    assert_eq!(
        drawn(&topology, &[finished], UNICODE),
        "\
demo  ✗ partly succeeded: 1 of 4 ends; 1 blocked

✓ a

✗ exhausted: a
✗ blocked: b at loop#2  ('c' became impossible)
✗ failure: b  (unsatisfied c:b.slot)"
    );
}

/// Each lineage of a resumed run is its own tree under its own name.
#[test]
fn several_branches_are_several_trees() {
    let topology = topology(&[("a", "summon")], &[], &[]);
    let run = branch(&[], &[settled("a", "", "resolved", &[])], &[]);
    let done = ended(run.clone(), &[("a", "", "success")]);
    assert_eq!(
        drawn(&topology, &[done, run], UNICODE),
        "\
demo  2 branches

execution_continuation:1  ✓ succeeded

✓ a

execution_continuation:1  ● in progress

✓ a"
    );
}

/// A group that settled names its outcomes, and says when it stopped early.
#[test]
fn a_settled_group_names_its_outcomes_and_an_early_stop() {
    let topology = topology(&[("a", "summon"), ("g", "group")], &[("a", "g")], &[]);
    let run = |outcomes: &[&str], stop| {
        let a = member(settled("a", "", "resolved", &["plum"]), "g", Some("g@"));
        drawn(
            &topology,
            &[branch(&[], &[a], &[cohort("g", "", outcomes, stop)])],
            UNICODE,
        )
    };
    assert!(run(&["kiwi"], None).ends_with("\n\ng: kiwi\n└ ✓ a: plum"));
    assert!(run(&["kiwi"], Some("s")).ends_with("\n\ng: kiwi  stopped early\n└ ✓ a: plum"));
    assert!(run(&[], None).ends_with("\n\ng\n└ ✓ a: plum"));
}

/// A listed run's standing is the headline's own: the same words, symbol and
/// color, followed by the Ritual's name and the run's identity.
#[test]
fn a_listed_run_states_its_standing_as_the_headline_does() {
    let topology = topology(&[("a", "summon"), ("b", "summon")], &[("a", "b")], &[]);
    let run = || branch(&[], &[settled("a", "", "resolved", &[])], &[]);
    let mut held = run();
    held["quiescent"] = json!(true);
    held["claimants"] = json!([claimant("held")]);
    let cases = [
        (
            ended(run(), &[("a", "", "success")]),
            "✓ succeeded",
            "+ succeeded",
        ),
        (
            ended(run(), &[("a", "", "failure")]),
            "✗ failed: 0 of 1 end succeeded",
            "x failed: 0 of 1 end succeeded",
        ),
        (run(), "● in progress", "* in progress"),
        (held, "● running or interrupted", "* running or interrupted"),
    ];
    for (branch, unicode, ascii) in cases {
        let headline = drawn(&topology, std::slice::from_ref(&branch), UNICODE);
        assert_eq!(headline.lines().next().unwrap(), format!("demo  {unicode}"));
        assert_eq!(
            listed_line(&topology, std::slice::from_ref(&branch), UNICODE),
            format!("{unicode}  demo  graph_instance:1")
        );
        assert_eq!(
            listed_line(&topology, std::slice::from_ref(&branch), PLAIN),
            format!("{ascii}  demo  graph_instance:1")
        );
    }
}

/// Without Unicode or color the listed run is ASCII, and color is the same
/// color the headline paints its standing with.
#[test]
fn a_listed_run_follows_the_terminal_as_the_headline_does() {
    let topology = topology(&[("a", "summon")], &[], &[]);
    let done = ended(
        branch(&[], &[settled("a", "", "resolved", &[])], &[]),
        &[("a", "", "success")],
    );
    let line = listed_line(&topology, std::slice::from_ref(&done), PLAIN);
    assert!(line.is_ascii(), "{line}");
    assert!(!line.contains('\u{1b}'), "{line}");

    let painted = listed_line(&topology, std::slice::from_ref(&done), COLOR);
    let headline = drawn(&topology, std::slice::from_ref(&done), COLOR);
    let standing = "\u{1b}[32m✓ succeeded\u{1b}[0m";
    assert!(
        headline.lines().next().unwrap().contains(standing),
        "{headline}"
    );
    assert_eq!(
        painted,
        format!("{standing}  \u{1b}[1mdemo\u{1b}[0m  graph_instance:1")
    );
}

/// An authored outcome name decides nothing about a listed run's standing:
/// the same recorded ends list the same way whatever the outcomes are called.
#[test]
fn a_listed_run_is_not_read_from_outcome_names() {
    let topology = topology(&[("a", "summon")], &[], &[]);
    let named = |outcome: &str| {
        ended(
            branch(&[], &[settled("a", "", "resolved", &[outcome])], &[]),
            &[("a", "", "success")],
        )
    };
    for outcome in ["failure", "kiwi", "failed"] {
        assert_eq!(
            listed_line(&topology, &[named(outcome)], UNICODE),
            "✓ succeeded  demo  graph_instance:1"
        );
    }
}

/// A run with other than one branch has no standing of its own, so its line
/// says how many branches it has, as the report's headline does.
#[test]
fn a_listed_run_with_several_branches_says_how_many() {
    let topology = topology(&[("a", "summon")], &[], &[]);
    let run = branch(&[], &[settled("a", "", "resolved", &[])], &[]);
    let done = ended(run.clone(), &[("a", "", "success")]);
    assert_eq!(
        listed_line(&topology, &[done, run], UNICODE),
        "2 branches  demo  graph_instance:1"
    );
    assert_eq!(
        listed_line(&topology, &[], UNICODE),
        "0 branches  demo  graph_instance:1"
    );
}

/// A run whose history cannot be read keeps its identity and says so, in
/// place of a standing, in each form.
#[test]
fn an_unreadable_run_is_listed_by_its_identity_with_a_note() {
    assert_eq!(
        unreadable("graph_instance:1", UNICODE),
        "graph_instance:1  (recorded history could not be read)"
    );
    let plain = unreadable("graph_instance:1", PLAIN);
    assert!(plain.is_ascii() && !plain.contains('\u{1b}'), "{plain}");
    assert!(unreadable("graph_instance:1", COLOR).contains("\u{1b}[2m"));
}

/// Members that ended alike share one line whatever their number, and only
/// the first few are named; a key is printed escaped.
#[test]
fn a_population_folds_by_how_its_members_ended() {
    let keys: Vec<String> = (0..7)
        .map(|n| format!("k{n}"))
        .chain(["a\u{1b}b".to_owned()])
        .collect();
    let members: Vec<Value> = keys
        .iter()
        .map(|key| {
            let mut member = settled("each", "", "resolved", &["plum"]);
            if key.starts_with('a') {
                member = unsettled("each", "", "active");
            }
            member["activation"] = json!(key);
            member["member"] = json!({
                "expansion": "expansion_instance:1", "occurrence": key, "key": key,
            });
            if key == "k6" {
                member["caches"] = json!(["cache 'c': discarded: timed out"]);
            }
            member
        })
        .collect();
    let mut branch = branch(&[], &members, &[]);
    let expansion = |site: &str, id: &str, members: &[String]| {
        json!({
            "expansion": id, "site": site, "scope": "",
            "producer": { "fact": "activation:0", "of": "split" },
            "disposition": "resolved", "members": members,
        })
    };
    branch["expansions"] = json!([
        expansion("other", "expansion_instance:2", &keys[..1]),
        expansion("sites", "expansion_instance:1", &keys),
    ]);
    let nodes = [
        ("each", "summon"),
        ("other", "expansion"),
        ("sites", "expansion"),
    ];
    assert_eq!(
        drawn(&topology(&nodes, &[], &[]), &[branch], PLAIN),
        "\
demo  * in progress

other  1 member
sites  8 members
|- + each: plum  (7: k0, k1, k2, k3, k4, 2 more)
| `- k6: cache 'c': discarded: timed out
`- * each  in progress  (1: a\\u{1b}b)"
    );
}
