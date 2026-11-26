use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerGraph, ExactReuseError, validate_exact_reuse};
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

fn n(name: &str) -> giwri_grammar::Name {
    giwri_grammar::Name::new(name).unwrap()
}

fn parse(text: &str) -> ConsumerRitual {
    let value: toml::Value = toml::from_str(&format!(
        "name='test'\nentries=['job']\n[argument.n]\nkind='json'\nshape={{type='integer',min=1,max=3}}\n{text}"
    ))
    .unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}

fn check(ritual: &ConsumerRitual) -> Result<(), ExactReuseError> {
    let graph = ConsumerGraph::from_ritual(ritual).unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    validate_exact_reuse(ritual, &graph, &analysis, &BTreeSet::new())
}

const GATED: &str = "outcomes.done={exit=0}\noutcomes.retry={exit=75}";

#[test]
fn a_conditional_input_must_be_a_classified_previous_input() {
    let ritual = ritual("", "{producer='job',outcome='retry'}", "");
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(
        validate_exact_reuse(&ritual, &graph, &analysis, &BTreeSet::from([(n("job"), 5)])),
        Err(ExactReuseError::InvalidConditionalInput {
            consumer: n("job"),
            index: 5,
        })
    );
}

#[test]
fn exact_reuse_outside_every_loop_is_unrestricted() {
    let ritual = parse("[summon.job]\ncommand=['true']\nreuse='exact'");
    assert_eq!(check(&ritual), Ok(()));
}

#[test]
fn only_a_named_entry_with_a_continuation_restricts_its_members() {
    let ritual = parse(&format!(
        "[summon.job]\ncommand=['true']\nreuse='exact'\n[summon.other]\ncommand=['true']\n{GATED}"
    ));
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let job = giwri_ritual::ConsumerGraphNode::Named(n("job"));
    for entry in [
        giwri_ritual::ConsumerGraphNode::Exhaustion(n("other")),
        giwri_ritual::ConsumerGraphNode::Named(n("other")),
    ] {
        let analysis = giwri_ritual::ConsumerLoopAnalysis {
            previous_inputs: BTreeSet::new(),
            loops: vec![giwri_ritual::AdmissionLoop {
                entry,
                members: BTreeSet::from([job.clone()]),
                parent: None,
            }],
        };
        assert_eq!(
            validate_exact_reuse(&ritual, &graph, &analysis, &BTreeSet::new()),
            Ok(())
        );
    }
}

#[test]
fn an_exhaustion_in_the_continuation_or_a_feeder_guard_is_followed() {
    let inner = format!(
        "[summon.inner]\ncommand=['true']\nafter=['job']\nmax_visits={{from='invocation.n'}}\nagain={{producer='inner',outcome='retry'}}\n{GATED}"
    );
    for text in [
        format!(
            "[summon.job]\ncommand=['true']\nreuse='exact'\nmax_visits={{from='invocation.n'}}\nagain={{any=[{{producer='job',outcome='retry'}},{{exhausted='inner'}}]}}\n{GATED}\n{inner}"
        ),
        format!(
            "[summon.job]\ncommand=['true']\nreuse='exact'\nmax_visits={{from='invocation.n'}}\nagain={{producer='gate',outcome='retry'}}\n{inner}\n[summon.gate]\ncommand=['true']\nwhen={{exhausted='inner'}}\n{GATED}"
        ),
    ] {
        assert_eq!(
            check(&parse(&text)),
            Err(ExactReuseError::WithoutVaryingInput {
                member: n("job"),
                entry: n("job"),
            }),
            "{text}"
        );
    }
}

#[test]
fn standard_input_from_loop_state_varies_with_the_visit() {
    let ritual = parse(&format!(
        "[summon.job]\ncommand=['true']\nreuse='exact'\nmax_visits={{from='invocation.n'}}\nagain={{producer='job',outcome='retry'}}\nstdin={{from='job.state.note'}}\nstate.note={{kind='file',initial='seed.out',previous='job.out'}}\nslots.out={{kind='file',path='/out'}}\n{GATED}\n[summon.seed]\ncommand=['true']\nslots.out={{kind='file',path='/out'}}"
    ));
    assert_eq!(check(&ritual), Ok(()));
}
