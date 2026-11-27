use giwri_grammar::ConsumerRitual;
use giwri_ritual::ConsumerGraph;

fn graph(
    extra: &str,
    template_input: &str,
) -> Result<ConsumerGraph, giwri_ritual::ConsumerGraphError> {
    let text = format!(
        "name='test'\nentries=['source']\n[ runtime.local ]\n[ summon.source ]\ncommand=['true']\nslots.items={{kind='collection',path='/out'}}\n[ summon.worker ]\ncommand=['true']\n{template_input}\n[ expansion.site ]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n{extra}"
    );
    let text = text.replacen(
        "entries=['source']",
        "entries=['source']\ndefault-runtime='local'",
        1,
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    ConsumerGraph::from_ritual(&ritual)
}

const INPUT: &str = "input=[{from='expansion.item',target='/item',access='read'}]";

#[test]
fn template_requires_exactly_one_item_input() {
    assert!(graph("", INPUT).is_ok());
    assert!(graph("", "").is_err());
    assert!(
        graph(
            "[summon.other]\ncommand=['true']\ninput=[{from='expansion.item',env='ITEM'}]",
            INPUT
        )
        .is_err()
    );
    assert!(
        graph(
            "",
            "input=[{from='expansion.item',env='ONE'},{from='expansion.item',env='TWO'}]"
        )
        .is_err()
    );
}

#[test]
fn dynamic_group_requires_fail_fast_and_forbids_gather_outcomes() {
    let no_stop = "[group.g]\nmembers=['site']\noutcomes.ok={all={disposition='resolved'}}";
    assert!(graph(no_stop, INPUT).is_err());
    let stopped = "[group.g]\nmembers=['site']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.stop='stopped'";
    assert!(graph(stopped, INPUT).is_ok());
    assert!(graph(stopped, &format!("{INPUT}\nambiguous_retry='unsafe'")).is_err());
    let mixed = "[group.g]\nmembers=['site','source']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.stop='stopped'";
    assert!(graph(mixed, INPUT).is_err());
    let gather = format!(
        "{stopped}\n[gather.gathered]\nexpansion='site'\nmember-slot='value'\nslots.population={{kind='collection'}}\noutcomes.ok={{all={{disposition='resolved'}}}}"
    );
    assert!(graph(&gather, INPUT).is_err());
}

#[test]
fn expansion_template_cannot_be_a_static_group_member() {
    let group = "[group.g]\nmembers=['worker']\noutcomes.ok={all={disposition='resolved'}}";
    assert!(graph(group, INPUT).is_err());
}
