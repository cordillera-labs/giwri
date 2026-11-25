use giwri_grammar::{ConsumerControl, Name};
use giwri_ritual::{
    ConsumerDependencySource as S, ConsumerDependencyUse as U, consumer_dependencies,
};

fn n(name: &str) -> Name {
    Name::new(name).unwrap()
}
fn control(text: &str) -> ConsumerControl {
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerControl::from_authored(&value, "ritual.summon.reader").unwrap()
}

#[test]
fn records_required_optional_predicate_and_state_dependencies() {
    let control = control(
        "input = [{ from = 'a.out', env = 'A' }, { from = 'b.out', env = 'B', optional = true }, { from = 'invocation.flag', env = 'F' }]\nwhen = { any = [{ producer = 'gate', outcome = 'ok' }, { exhausted = 'inner' }] }\nagain = { producer = 'decide', outcome = 'retry' }\nstate.plan = { kind = 'tree', initial = 'prepare.plan', previous = 'fold.plan' }",
    );
    let deps = consumer_dependencies(&control);
    for (source, usage) in [
        (
            S::Node(n("a")),
            U::Input {
                index: 0,
                optional: false,
            },
        ),
        (
            S::Node(n("b")),
            U::Input {
                index: 1,
                optional: true,
            },
        ),
        (S::Node(n("gate")), U::When),
        (S::Exhaustion(n("inner")), U::When),
        (S::Node(n("decide")), U::Again),
        (S::Node(n("prepare")), U::Initial(n("plan"))),
        (S::Node(n("fold")), U::Previous(n("plan"))),
    ] {
        assert!(
            deps.iter()
                .any(|dep| dep.source == source && dep.usage == usage),
            "missing {source:?} {usage:?}"
        );
    }
    assert_eq!(deps.len(), 7);
}

#[test]
fn keeps_self_references_and_expansion_item_for_later_classification() {
    let control = control(
        "input = [{ from = 'reader.state.plan', env = 'PLAN' }, { from = 'reader.work', env = 'OLD', optional = true }, { from = 'expansion.item', env = 'ITEM' }]\nafter = ['a']",
    );
    let deps = consumer_dependencies(&control);
    assert!(deps.iter().any(|dep| dep.source == S::Node(n("reader"))
        && dep.usage
            == U::Input {
                index: 1,
                optional: true
            }));
    assert!(deps.iter().any(|dep| dep.source == S::ExpansionItem));
    assert!(
        deps.iter()
            .any(|dep| dep.source == S::Node(n("a")) && dep.usage == U::When)
    );
}

#[test]
fn review_loop_extracts_distinct_decision_and_previous_requirements() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-review-loop.toml"
    ))
    .unwrap();
    let mut fields = document["ritual"]["summon"]["review"]
        .as_table()
        .unwrap()
        .clone();
    fields.retain(|key, _| {
        [
            "input",
            "stdin",
            "when",
            "after",
            "again",
            "max_visits",
            "state",
            "outcomes",
        ]
        .contains(&key)
    });
    let parsed =
        ConsumerControl::from_authored(&toml::Value::Table(fields), "ritual.summon.review")
            .unwrap();
    let deps = consumer_dependencies(&parsed);
    assert!(
        deps.iter()
            .any(|dep| dep.source == S::Node(n("decide")) && dep.usage == U::Again)
    );
    assert!(
        deps.iter()
            .any(|dep| dep.source == S::Node(n("prepare")) && dep.usage == U::Initial(n("plan")))
    );
    assert!(
        deps.iter()
            .any(|dep| dep.source == S::Node(n("fold")) && dep.usage == U::Previous(n("plan")))
    );
}
