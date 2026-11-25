use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerGraph, validate_exact_reuse};
use std::collections::{BTreeMap, BTreeSet};

fn validate(source: &str) -> Result<(), String> {
    let value: toml::Value = toml::from_str(source).unwrap();
    let ritual = ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).map_err(|error| format!("{error:?}"))?;
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .map_err(|error| format!("{error:?}"))?;
    validate_exact_reuse(&ritual, &graph, &analysis, &BTreeSet::new())
        .map_err(|error| format!("{error:?}"))
}

#[test]
fn exact_reuse_fixture_is_accepted_only_with_iteration_number() {
    let source = include_str!("../../../giwri-cli/tests/fixtures/admission-exact-reuse.toml");
    validate(source).expect("varying iteration.number input satisfies exact-reuse restriction");

    let without_iteration = source.replace(
        "input = [{ from = \"job.iteration.number\", env = \"ROUND\" }]\n",
        "",
    );
    assert_ne!(
        without_iteration, source,
        "the varying input mutation applies"
    );
    let error = validate(&without_iteration).expect_err("stateless exact retry must be refused");
    assert!(
        error.contains("WithoutVaryingInput"),
        "expected the exact-reuse rule, got {error}"
    );
}
