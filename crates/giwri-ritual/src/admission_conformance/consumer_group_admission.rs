use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{ConsumerGraph, validate_group_admissions};
use std::collections::{BTreeMap, BTreeSet};

fn setup(body: &str) -> (ConsumerRitual, ConsumerGraph) {
    let text = format!(
        "name='test'\nentries=['start']\n[summon.start]\ncommand=['true']\nslots.x={{kind='file',path='/out'}}\n{body}\n[group.g]\nmembers=['a','b']\noutcomes.done={{all='resolved'}}"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    (ritual, graph)
}

#[test]
fn same_alternatives_and_anchor_admit_group_members_together() {
    let (ritual, graph) = setup(
        "[summon.a]\ncommand=['true']\ninput=[{from='start.x',target='/in/x',access='read'}]\n[summon.b]\ncommand=['true']\ninput=[{from='start.x',target='/in/y',access='read'}]",
    );
    validate_group_admissions(&ritual, &graph, &BTreeSet::new(), 100).unwrap();
}

#[test]
fn different_alternatives_or_anchors_and_member_ancestry_are_refused() {
    for body in [
        "[summon.a]\ncommand=['true']\nafter=['start']\n[summon.b]\ncommand=['true']",
        "[summon.a]\ncommand=['true']\ninput=[{from='start.x',target='/in/x',access='read'}]\n[summon.b]\ncommand=['true']",
        "[summon.a]\ncommand=['true']\nslots.x={kind='file',path='/out'}\n[summon.b]\ncommand=['true']\ninput=[{from='a.x',target='/in/x',access='read'}]",
    ] {
        let (ritual, graph) = setup(body);
        assert!(
            validate_group_admissions(&ritual, &graph, &BTreeSet::<(Name, usize)>::new(), 100)
                .is_err(),
            "{body}"
        );
    }
}

#[test]
fn feature_loop_static_group_has_common_admission() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"
    ))
    .unwrap();
    let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let previous = graph
        .classify_previous_inputs(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    validate_group_admissions(&ritual, &graph, &previous, 100).unwrap();
}
