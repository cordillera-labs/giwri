use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerGraph, validate_consumer_loops};
use std::collections::{BTreeMap, BTreeSet};

fn parse(text: &str) -> ConsumerRitual {
    let doc: toml::Value = toml::from_str(text).unwrap();
    ConsumerRitual::from_authored(&doc["ritual"], "ritual").unwrap()
}

#[test]
fn review_and_feature_specimens_pass_combined_loop_checks() {
    for text in [
        include_str!("../../../giwri-cli/tests/fixtures/admission-review-loop.toml"),
        include_str!("../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"),
    ] {
        let ritual = parse(text);
        let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
        let analysis =
            validate_consumer_loops(&ritual, &graph, &BTreeMap::new(), &BTreeSet::new(), 100)
                .unwrap();
        assert_ne!(
            analysis.loops,
            [] as [giwri_ritual::AdmissionLoop<giwri_ritual::ConsumerGraphNode>; 0]
        );
    }
}

#[test]
fn combined_analysis_refuses_group_with_different_anchors() {
    let text = "[ritual]\nname='test'\nentries=['start']\n[ritual.summon.start]\ncommand=['true']\nslots.x={kind='file',path='/out'}\n[ritual.summon.a]\ncommand=['true']\ninput=[{from='start.x',target='/in/x',access='read'}]\n[ritual.summon.b]\ncommand=['true']\n[ritual.group.g]\nmembers=['a','b']\noutcomes.done={all='resolved'}";
    let ritual = parse(text);
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    assert!(
        validate_consumer_loops(&ritual, &graph, &BTreeMap::new(), &BTreeSet::new(), 100).is_err()
    );
}

#[test]
fn review_state_previous_must_be_a_loop_member() {
    let text = include_str!("../../../giwri-cli/tests/fixtures/admission-review-loop.toml")
        .replace("previous = \"fold.plan\"", "previous = \"prepare.plan\"");
    let ritual = parse(&text);
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    assert!(
        validate_consumer_loops(&ritual, &graph, &BTreeMap::new(), &BTreeSet::new(), 100).is_err()
    );
}
