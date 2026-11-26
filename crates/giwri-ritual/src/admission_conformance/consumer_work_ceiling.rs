use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{
    AdmissionLoop, ConsumerGraphNode, MAX_CONSUMER_ACTIVATIONS, analyze_work_ceiling,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

fn n(s: &str) -> Name {
    Name::new(s).unwrap()
}
fn node(s: &str) -> ConsumerGraphNode {
    ConsumerGraphNode::Named(n(s))
}
fn ritual() -> ConsumerRitual {
    let text = "name='test'\nentries=['outer']\n[argument.n]\nkind='json'\nshape={type='integer',min=1,max=3}\n[argument.m]\nkind='json'\nshape={type='integer',min=1,max=4}\n[summon.outer]\ncommand=['true']\nmax_visits={from='invocation.n'}\n[summon.inner]\ncommand=['true']\nmax_visits={from='invocation.m'}\n[summon.side]\ncommand=['true']\n[summon.report]\ncommand=['true']";
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}
fn forest() -> Vec<AdmissionLoop<ConsumerGraphNode>> {
    vec![
        AdmissionLoop {
            entry: node("outer"),
            members: BTreeSet::from([node("outer"), node("inner")]),
            parent: None,
        },
        AdmissionLoop {
            entry: node("inner"),
            members: BTreeSet::from([node("inner")]),
            parent: Some(node("outer")),
        },
    ]
}
#[test]
fn counts_nested_visits_side_branches_and_lifted_exits() {
    let scopes = BTreeMap::from([
        (n("outer"), Some(n("outer"))),
        (n("inner"), Some(n("inner"))),
        (n("side"), Some(n("inner"))),
        (n("report"), Some(n("outer"))),
    ]);
    let report = analyze_work_ceiling(&ritual(), &forest(), &scopes, &BTreeMap::new()).unwrap();
    assert_eq!(report.total, 30);
    assert_eq!(report.per_summon[&n("inner")], 12);
    assert_eq!(report.per_summon[&n("report")], 3);
    assert!(report.total <= MAX_CONSUMER_ACTIVATIONS);
}
#[test]
fn refuses_missing_scopes_unknown_scopes_and_unbounded_total() {
    let mut scopes = BTreeMap::from([
        (n("outer"), Some(n("outer"))),
        (n("inner"), Some(n("inner"))),
        (n("side"), Some(n("inner"))),
        (n("report"), Some(n("outer"))),
    ]);
    scopes.remove(&n("side"));
    assert!(analyze_work_ceiling(&ritual(), &forest(), &scopes, &BTreeMap::new()).is_err());
    scopes.insert(n("side"), Some(n("missing")));
    assert!(analyze_work_ceiling(&ritual(), &forest(), &scopes, &BTreeMap::new()).is_err());
}

#[test]
fn shared_template_counts_each_sites_population_and_enforces_ceiling() {
    let text = "name='test'\nentries=['source']\n[summon.source]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n[summon.worker]\ncommand=['true']\ninput=[{from='expansion.item',env='ITEM'}]\n[expansion.first]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n[expansion.second]\ntemplate='worker'\ncollection='source.items'\nkey='id'";
    let value: toml::Value = toml::from_str(text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    let scopes = BTreeMap::from([(n("source"), None), (n("first"), None), (n("second"), None)]);
    let limits = BTreeMap::from([(n("first"), 2), (n("second"), 3)]);
    let report = analyze_work_ceiling(&ritual, &[], &scopes, &limits).unwrap();
    assert_eq!(report.per_summon[&n("worker")], 5);
    assert_eq!(report.total, 6);
    let limits = BTreeMap::from([(n("first"), MAX_CONSUMER_ACTIVATIONS), (n("second"), 1)]);
    assert!(analyze_work_ceiling(&ritual, &[], &scopes, &limits).is_err());
    assert!(analyze_work_ceiling(&ritual, &[], &scopes, &BTreeMap::new()).is_err());
}

#[test]
fn rejects_more_than_the_permitted_nesting_depth() {
    let mut text = "name='test'\nentries=['l0']\n[argument.n]\nkind='json'\nshape={type='integer',min=1,max=1}\n".to_owned();
    let mut loops = Vec::new();
    let mut scopes = BTreeMap::new();
    for index in 0..=giwri_ritual::MAX_CONSUMER_LOOP_DEPTH {
        let name = format!("l{index}");
        write!(
            text,
            "[summon.{name}]\ncommand=['true']\nmax_visits={{from='invocation.n'}}\n"
        )
        .unwrap();
        loops.push(AdmissionLoop {
            entry: node(&name),
            members: BTreeSet::from([node(&name)]),
            parent: index
                .checked_sub(1)
                .map(|parent| node(&format!("l{parent}"))),
        });
        scopes.insert(n(&name), Some(n(&name)));
    }
    let value: toml::Value = toml::from_str(&text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    assert!(matches!(
        analyze_work_ceiling(&ritual, &loops, &scopes, &BTreeMap::new()),
        Err(giwri_ritual::ConsumerWorkError::NestingLimit { .. })
    ));
}

#[test]
fn refuses_a_forest_that_does_not_match_the_declared_budgets() {
    use giwri_ritual::ConsumerWorkError;
    let scopes = BTreeMap::from([
        (n("outer"), Some(n("outer"))),
        (n("inner"), Some(n("inner"))),
        (n("side"), None),
        (n("report"), None),
    ]);
    let looped = |entry: ConsumerGraphNode, parent: Option<ConsumerGraphNode>| AdmissionLoop {
        members: BTreeSet::from([entry.clone()]),
        entry,
        parent,
    };
    let exhaustion = ConsumerGraphNode::Exhaustion(n("outer"));
    for loops in [
        vec![looped(exhaustion.clone(), None)],
        vec![
            looped(node("outer"), None),
            looped(node("inner"), Some(exhaustion)),
        ],
        vec![looped(node("side"), None)],
        vec![looped(node("outer"), None), looped(node("outer"), None)],
        vec![looped(node("outer"), None)],
        vec![
            looped(node("outer"), Some(node("inner"))),
            looped(node("inner"), Some(node("outer"))),
        ],
        vec![
            looped(node("outer"), None),
            looped(node("inner"), Some(node("side"))),
        ],
    ] {
        assert_eq!(
            analyze_work_ceiling(&ritual(), &loops, &scopes, &BTreeMap::new()),
            Err(ConsumerWorkError::InvalidForest),
            "{loops:?}"
        );
    }
}

#[test]
fn refuses_a_site_whose_template_is_not_a_summon() {
    let text = "name='test'\nentries=['source']\n[summon.source]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n[expansion.site]\ntemplate='missing'\ncollection='source.items'\nkey='id'";
    let value: toml::Value = toml::from_str(text).unwrap();
    let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
    let scopes = BTreeMap::from([(n("source"), None), (n("site"), None)]);
    let limits = BTreeMap::from([(n("site"), 2)]);
    assert_eq!(
        analyze_work_ceiling(&ritual, &[], &scopes, &limits),
        Err(giwri_ritual::ConsumerWorkError::UnknownTemplate(n(
            "missing"
        )))
    );
}
