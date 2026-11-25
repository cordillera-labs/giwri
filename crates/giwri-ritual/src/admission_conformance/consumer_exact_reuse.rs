use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerGraph, validate_exact_reuse};
use std::collections::{BTreeMap, BTreeSet};

fn ritual(input: &str, again: &str, extra: &str) -> ConsumerRitual {
    let text = format!(
        "name='test'\nentries=['job']\n[argument.n]\nkind='json'\nshape={{type='integer',min=1,max=3}}\n[summon.job]\ncommand=['true']\nreuse='exact'\nmax_visits={{from='invocation.n'}}\nagain={again}\n{input}\nslots.out={{kind='file',path='/out'}}\noutcomes.done={{exit=0}}\noutcomes.retry={{exit=75}}\n{extra}"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}
fn validate(ritual: &ConsumerRitual) -> bool {
    let graph = ConsumerGraph::from_ritual(ritual).unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    validate_exact_reuse(ritual, &graph, &analysis, &BTreeSet::new()).is_ok()
}
#[test]
fn stateless_retry_requires_a_varying_input() {
    let again = "{producer='job',outcome='retry'}";
    assert!(!validate(&ritual("", again, "")));
    assert!(validate(&ritual(
        "input=[{from='job.iteration.number',env='ROUND'}]",
        again,
        ""
    )));
}
#[test]
fn required_data_feed_counts_transitively() {
    let gate = "[summon.gate]\ncommand=['true']\ninput=[{from='job.out',target='/in',access='read'}]\noutcomes.done={exit=0}\noutcomes.retry={exit=75}";
    let again = "{producer='gate',outcome='retry'}";
    assert!(!validate(&ritual("", again, gate)));
    assert!(validate(&ritual(
        "input=[{from='job.iteration.number',env='ROUND'}]",
        again,
        gate
    )));
}

#[test]
fn previous_input_only_varies_when_its_producer_is_unconditional() {
    let ritual = ritual(
        "input=[{from='job.out',target='/in',access='read',optional=true}]",
        "{producer='job',outcome='retry'}",
        "",
    );
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    let input = (giwri_grammar::Name::new("job").unwrap(), 0);
    assert!(analysis.previous_inputs.contains(&input));
    assert!(validate_exact_reuse(&ritual, &graph, &analysis, &BTreeSet::new()).is_ok());
    assert!(validate_exact_reuse(&ritual, &graph, &analysis, &BTreeSet::from([input])).is_err());
}
