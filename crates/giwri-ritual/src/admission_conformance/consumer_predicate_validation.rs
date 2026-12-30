use giwri_grammar::ConsumerRitual;
use giwri_ritual::ConsumerGraph;

fn graph(predicate: &str, suffix: &str) -> Result<ConsumerGraph, giwri_ritual::ConsumerGraphError> {
    let text = format!(
        "name='test'\nentries=['source']\n[summon.source]\ncommand=['true']\nslots.verdict={{kind='json',path='/out',shape={{type='object',fields={{ok={{type='boolean'}}}}}}}}\noutcomes.pass={{exit=0}}\noutcomes.fail={{exit=1}}\n[summon.consumer]\ncommand=['true']\nwhen={predicate}\n{suffix}"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    ConsumerGraph::from_ritual(&ConsumerRitual::from_authored(&value, "ritual").unwrap())
}

#[test]
fn predicate_outcomes_and_json_values_must_exist_and_match_shapes() {
    assert!(graph("{producer='source',outcome='pass'}", "").is_ok());
    assert!(graph("{value='source.verdict.ok',eq=true}", "").is_ok());
    assert!(graph("{producer='source',outcome='missing'}", "").is_err());
    assert!(graph("{value='source.verdict.missing',eq=true}", "").is_err());
    assert!(graph("{value='source.verdict.ok',eq='yes'}", "").is_err());
    assert!(graph("{exhausted='source'}", "").is_err());
}

#[test]
fn individual_group_members_are_not_predicate_sources() {
    let group = "[group.g]\nmembers=['source']\noutcomes.pass={all='pass'}";
    assert!(graph("{producer='source',outcome='pass'}", group).is_err());
    assert!(graph("{producer='g',outcome='pass'}", group).is_ok());
}

fn predicates(predicate: &str) -> Result<(), &'static str> {
    let text = format!(
        "name='test'\nentries=['source']\n[argument.n]\nkind='json'\nshape={{type='integer',min=1,max=3}}\n[summon.source]\ncommand=['true']\noutcomes.pass={{exit=0}}\noutcomes.fail={{exit=1}}\n[summon.member]\ncommand=['true']\noutcomes.done={{exit=0}}\noutcomes.retry={{exit=1}}\n[group.g]\nmembers=['member']\noutcomes.done={{all='done'}}\n[summon.items]\ncommand=['true']\nslots.list={{kind='collection',path='/out'}}\n[summon.worker]\ncommand=['true']\n[expansion.site]\ntemplate='worker'\ncollection='items.list'\nkey='id'\n[gather.all]\nexpansion='site'\nmember-slot='out'\n[summon.snapshot]\ncapture={{source='external/'}}\nslots.tree={{kind='tree'}}\n[summon.consumer]\ncommand=['true']\nwhen={predicate}"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    giwri_ritual::validate_consumer_predicates(
        &ConsumerRitual::from_authored(&value, "ritual").unwrap(),
    )
    .map_err(|error| error.reason)
}

#[test]
fn each_unsuitable_atom_names_its_reason() {
    let member = "a predicate cannot name an individual cohort member";
    for (predicate, reason) in [
        ("{value='member.disposition',eq='resolved'}", member),
        ("{value='member.state.s',eq=1}", member),
        ("{value='member.iteration.number',eq=1}", member),
        (
            "{value='all.population',eq=1}",
            "value comparison requires a compatible constrained JSON scalar",
        ),
        (
            "{producer='nobody',disposition='resolved'}",
            "unknown disposition producer",
        ),
        (
            "{producer='snapshot',disposition='execution_failed',attempt={kind='timed_out'}}",
            "attempt predicates require a non-reused command Summon",
        ),
    ] {
        assert_eq!(predicates(predicate), Err(reason), "{predicate}");
    }
}

#[test]
fn every_kind_of_producer_has_a_disposition() {
    for producer in ["source", "g", "all", "site"] {
        let predicate = format!("{{producer='{producer}',disposition='resolved'}}");
        assert_eq!(predicates(&predicate), Ok(()), "{predicate}");
    }
}

#[test]
fn a_value_test_on_an_invocation_argument_names_no_producer() {
    assert_eq!(predicates("{value='invocation.n',eq=1}"), Ok(()));
}
