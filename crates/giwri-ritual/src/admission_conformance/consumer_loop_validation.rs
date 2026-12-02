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
    let text = "[ritual]\nname='test'\nentries=['start']\n[ritual.summon.start]\ncommand=['true']\nslots.x={kind='file',path='/out'}\n[ritual.summon.a]\ncommand=['true']\ninput=[{from='start.x',target='/in/x',access='read'}]\n[ritual.summon.b]\ncommand=['true']\n[ritual.group.g]\nmembers=['a','b']\noutcomes.done={all={disposition='resolved'}}";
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

#[test]
fn misplaced_state_is_refused_by_the_loop_analysis() {
    use giwri_grammar::Name;
    use giwri_ritual::{
        ConsumerGraphError, ConsumerGraphNode, ConsumerLoopValidationError, LoopForestError,
        SkeletonError,
    };
    let n = |name: &str| Name::new(name).unwrap();
    let start = "[ritual]\nname='t'\nentries=['start']\n[ritual.summon.start]\ncommand=['true']\nslots.x={kind='file',path='/out'}\n";
    let looped = "[ritual.argument.n]\nkind='json'\nshape={type='integer',min=1,max=3}\n[ritual.summon.a]\ncommand=['true']\nmax_visits={from='invocation.n'}\nagain={producer='a',outcome='retry'}\noutcomes.done={exit=0}\noutcomes.retry={exit=75}\nslots.x={kind='file',path='/out'}\n";
    for (text, expected) in [
        (
            format!(
                "{start}[ritual.summon.a]\ncommand=['true']\nstate.s={{kind='file',initial='start.x',previous='a.x'}}\nslots.x={{kind='file',path='/out'}}"
            ),
            ConsumerGraphError::MissingVisitBudget(n("a")),
        ),
        (
            format!("{start}{looped}state.s={{kind='file',initial='a.x',previous='a.x'}}"),
            ConsumerGraphError::Skeleton(SkeletonError::Cycle(ConsumerGraphNode::Named(n("a")))),
        ),
        (
            format!("{start}{looped}state.s={{kind='file',initial='start.x',previous='start.x'}}"),
            ConsumerGraphError::LoopForest(LoopForestError::BackProducerOutside {
                entry: ConsumerGraphNode::Named(n("a")),
                producer: ConsumerGraphNode::Named(n("start")),
            }),
        ),
    ] {
        let ritual = parse(&text);
        let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
        assert_eq!(
            validate_consumer_loops(&ritual, &graph, &BTreeMap::new(), &BTreeSet::new(), 100),
            Err(ConsumerLoopValidationError::Graph(expected)),
            "{text}"
        );
    }
}
