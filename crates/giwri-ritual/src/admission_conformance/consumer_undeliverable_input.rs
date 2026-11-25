use giwri_grammar::{ConsumerControl, Name};
use giwri_ritual::{ConsumerGraph, ConsumerGraphError, ConsumerGraphNode, ConsumerGraphSite};
use std::collections::{BTreeMap, BTreeSet};

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

#[test]
fn optional_self_read_outside_a_loop_is_refused_as_undeliverable() {
    let authored: toml::Value =
        toml::from_str("input=[{from='job.out',target='/in/out',access='read',optional=true}]")
            .unwrap();
    let controls = BTreeMap::from([(
        name("job"),
        ConsumerControl::from_authored(&authored, "ritual.summon.job").unwrap(),
    )]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();

    assert!(matches!(
        graph.classify_previous_inputs(&BTreeMap::new(), &BTreeSet::new()),
        Err(ConsumerGraphError::UndeliverableInput { consumer, index: 0, producer })
            if consumer == name("job") && producer == ConsumerGraphNode::Named(name("job"))
    ));
}

#[test]
fn optional_template_self_read_is_not_refused_by_the_non_template_guard() {
    let source: toml::Value = toml::from_str("").unwrap();
    let worker: toml::Value =
        toml::from_str("input=[{from='worker.out',target='/in/old',access='read',optional=true}]")
            .unwrap();
    let controls = BTreeMap::from([
        (
            name("source"),
            ConsumerControl::from_authored(&source, "ritual.summon.source").unwrap(),
        ),
        (
            name("worker"),
            ConsumerControl::from_authored(&worker, "ritual.summon.worker").unwrap(),
        ),
    ]);
    let sites = BTreeMap::from([(
        name("site"),
        ConsumerGraphSite {
            template: name("worker"),
            collection_producer: name("source"),
        },
    )]);
    let graph =
        ConsumerGraph::from_parts(&controls, &sites, &BTreeMap::new(), &BTreeMap::new()).unwrap();

    assert!(
        graph
            .classify_previous_inputs(&BTreeMap::new(), &BTreeSet::new())
            .is_ok()
    );
}
