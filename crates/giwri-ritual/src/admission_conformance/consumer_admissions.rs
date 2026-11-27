use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{ConsumerGraph, ConsumerGraphNode, compile_consumer_admissions};
use std::collections::{BTreeMap, BTreeSet};
fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}
fn node(value: &str) -> ConsumerGraphNode {
    ConsumerGraphNode::Named(n(value))
}

#[test]
fn review_continuation_waits_for_fold_but_decides_at_gate() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-review-loop.toml"
    ))
    .unwrap();
    let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let loops = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    let admissions =
        compile_consumer_admissions(&ritual, &graph, &loops.previous_inputs, 100).unwrap();
    let review = &admissions[&n("review")];
    assert_eq!(review.first[0].frontier, BTreeSet::from([node("prepare")]));
    assert_eq!(review.again[0].frontier, BTreeSet::from([node("fold")]));
    assert_eq!(
        review.again[0].decision_point,
        BTreeSet::from([node("decide")])
    );
}

#[test]
fn self_written_state_remains_a_continuation_requirement() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"
    ))
    .unwrap();
    let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let loops = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    let admissions =
        compile_consumer_admissions(&ritual, &graph, &loops.previous_inputs, 100).unwrap();
    assert!(
        admissions[&n("plan")].again[0]
            .requirements
            .contains(&node("plan"))
    );
}

#[test]
fn expansion_site_is_admitted_from_its_collection_not_its_template() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"
    ))
    .unwrap();
    let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let loops = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    let admissions =
        compile_consumer_admissions(&ritual, &graph, &loops.previous_inputs, 100).unwrap();
    assert_eq!(
        admissions[&n("code_reviews")].first[0].frontier,
        BTreeSet::from([node("split")])
    );
    assert!(!admissions.contains_key(&n("code_review")));
}

#[test]
fn cohort_models_distinguish_static_groups_and_dynamic_gathers() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"
    ))
    .unwrap();
    let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    let cohorts = giwri_ritual::compile_consumer_cohorts(
        &ritual,
        &giwri_ritual::derive_result_alphabets(&ritual).unwrap(),
    )
    .unwrap();
    assert!(
        matches!(&cohorts[&n("test_shards")].members, giwri_ritual::ConsumerCohortMembers::Static(members) if members.len() == 3)
    );
    assert!(
        matches!(&cohorts[&n("code_review_results")].members, giwri_ritual::ConsumerCohortMembers::Expansion { site, template } if site == &n("code_reviews") && template == &n("code_review"))
    );
    assert!(cohorts[&n("test_shards")].fail_fast.is_some());
    assert!(cohorts[&n("code_review_results")].outcomes.is_some());
}

#[test]
fn gather_population_alphabet_includes_cancelled_members_under_fail_fast() {
    let text = "name='test'\nentries=['source']\n[summon.source]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n[summon.worker]\ncommand=['true']\ninput=[{from='expansion.item',target='/item',access='read'}]\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n[group.g]\nmembers=['site']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.stopped='stopped'\n[gather.results]\nexpansion='site'\nmember-slot='result'\nslots.population={kind='collection'}";
    let value: toml::Value = toml::from_str(text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    let cohorts = giwri_ritual::compile_consumer_cohorts(
        &ritual,
        &giwri_ritual::derive_result_alphabets(&ritual).unwrap(),
    )
    .unwrap();
    assert!(
        cohorts[&n("results")].member_alphabets[&n("worker")]
            .contains(&BTreeSet::from([n("cancelled")]))
    );
}
