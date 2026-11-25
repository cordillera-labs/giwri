use giwri_grammar::ConsumerRitual;
use giwri_ritual::ConsumerGraph;

fn graph(
    initial: &str,
    previous: &str,
    kind: &str,
    extra: &str,
) -> Result<ConsumerGraph, giwri_ritual::ConsumerGraphError> {
    let text = format!(
        "name='test'\nentries=['entry']\n[argument.n]\nkind='json'\nshape={{type='integer',min=1,max=5}}\n[argument.text]\nkind='json'\nshape={{type='string',max_bytes=10}}\n[summon.entry]\ncommand=['true']\nmax_visits={{from='invocation.n'}}\nagain={{producer='entry',outcome='retry'}}\nstate.value={{kind='{kind}',{extra} initial='{initial}',previous='{previous}'}}\nslots.data={{kind='json',path='/out',shape={{type='string',max_bytes=8}}}}\noutcomes.ok={{exit=0}}\noutcomes.retry={{exit=1}}\n"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    ConsumerGraph::from_ritual(&ritual)
}

#[test]
fn state_sources_must_refine_the_declared_contract() {
    assert!(
        graph(
            "invocation.text",
            "entry.data",
            "json",
            "shape={type='string',max_bytes=10},"
        )
        .is_ok()
    );
    assert!(
        graph(
            "invocation.text",
            "entry.data",
            "json",
            "shape={type='string',max_bytes=5},"
        )
        .is_err()
    );
    assert!(graph("project.capture", "entry.data", "tree", "").is_err());
    assert!(graph("invocation.missing", "entry.data", "json", "").is_err());
    assert!(graph("invocation.text", "entry.missing", "json", "").is_err());
    assert!(graph("invocation.text.field", "entry.data", "json", "").is_err());
}
