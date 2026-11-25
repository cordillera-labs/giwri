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
    let text = r"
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
";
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
fn a_guarded_source_is_ordered_before_its_reader_but_is_never_a_requirement() {
    // The reference model keeps the guarded source in the required skeleton:
    // the branch it selects runs inside the reader's occurrence, so it belongs
    // to the reader's loop. Only the classifier is an unconditional requirement.
    let graph = ConsumerGraph::from_ritual(&specimen()).unwrap();
    let both = BTreeSet::from([node("selected"), node("join")]);
    for skeleton in [
        graph.required_skeleton().unwrap(),
        graph.skeleton(&BTreeSet::new()).unwrap(),
    ] {
        assert_eq!(
            skeleton.frontier(&both).unwrap(),
            BTreeSet::from([node("join")])
        );
    }
}

#[test]
fn a_recurring_conditional_branch_is_a_member_of_its_loop() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-conditional-revenance.toml"
    ))
    .unwrap();
    let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(
        analysis.loops[0].members,
        BTreeSet::from([node("classify"), node("auth"), node("api"), node("join")])
    );
}

#[test]
fn a_published_value_orders_its_publish_summon() {
    let text = r"
name = 'publish-order'
entries = ['build']
[summon.build]
command = ['true']
slots.file = { kind = 'file', path = '/out/file' }
[summon.deliver]
publish = { from = 'build.file', destination = 'delivered' }
";
    let parsed: toml::Value = toml::from_str(text).unwrap();
    let ritual = ConsumerRitual::from_authored(&parsed, "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let admissions = compile_consumer_admissions(&ritual, &graph, &BTreeSet::new(), 100).unwrap();
    assert_eq!(
        admissions[&n("deliver")].first[0].frontier,
        BTreeSet::from([node("build")])
    );
}
