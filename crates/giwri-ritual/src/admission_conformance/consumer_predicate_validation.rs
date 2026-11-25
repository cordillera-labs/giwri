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
