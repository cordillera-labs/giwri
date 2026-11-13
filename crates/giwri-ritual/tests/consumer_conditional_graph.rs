//! Guards are admission evidence, not historical optional reads.
//! This tests the staged production graph and admission compiler directly.
use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{ConsumerGraph, ConsumerGraphNode, compile_consumer_admissions};
use std::collections::{BTreeMap, BTreeSet};

fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}
fn node(value: &str) -> ConsumerGraphNode {
    ConsumerGraphNode::Named(n(value))
}
fn specimen() -> ConsumerRitual {
    let text = r#"
name = 'guarded-fan-in'
entries = ['classify']
[summon.classify]
command = ['true']
outcomes.pick = { exit = 0 }
outcomes.other = { exit = 1 }
[summon.selected]
command = ['true']
when = { producer = 'classify', outcome = 'pick' }
slots.report = { kind = 'file', path = '/out/report' }
[summon.join]
command = ['true']
input = [{ from = 'selected.report', target = '/in/report', access = 'read', when = { producer = 'classify', outcome = 'pick' } }]
"#;
    let parsed: toml::Value = toml::from_str(text).unwrap();
    ConsumerRitual::from_authored(&parsed, "ritual").unwrap()
}

#[test]
fn admission_waits_for_classifier_even_if_guarded_source_is_excluded() {
    let ritual = specimen();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let analyzed = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    assert!(
        analyzed.previous_inputs.is_empty(),
        "guarded sources are not classified as optional historical reads"
    );
    let admissions =
        compile_consumer_admissions(&ritual, &graph, &analyzed.previous_inputs, 100).unwrap();
    let join = &admissions[&n("join")].first;
    assert_eq!(join.len(), 1);
    assert_eq!(join[0].requirements, BTreeSet::from([node("classify")]));
    assert_eq!(join[0].frontier, BTreeSet::from([node("classify")]));
}

#[test]
fn required_skeleton_never_treats_a_guarded_source_as_unconditional() {
    let graph = ConsumerGraph::from_ritual(&specimen()).unwrap();
    let required = graph.required_skeleton().unwrap();
    let frontier = required
        .frontier(&BTreeSet::from([node("selected"), node("join")]))
        .unwrap();
    assert_eq!(frontier, BTreeSet::from([node("selected"), node("join")]));
    // The full skeleton still records the possible dependency for static
    // reachability; actual admission decides whether the guarded edge exists.
    let full = graph.skeleton(&BTreeSet::new()).unwrap();
    assert_eq!(
        full.frontier(&BTreeSet::from([node("selected"), node("join")]))
            .unwrap(),
        BTreeSet::from([node("join")])
    );
}
