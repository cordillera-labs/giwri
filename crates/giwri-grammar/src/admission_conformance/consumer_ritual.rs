use giwri_grammar::ConsumerRitual;

#[test]
fn parses_whole_rituals_from_the_plan() {
    for text in [
        include_str!("../../../giwri-cli/tests/fixtures/admission-repair.toml"),
        include_str!("../../../giwri-cli/tests/fixtures/admission-review-loop.toml"),
        include_str!("../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"),
    ] {
        let document: toml::Value = toml::from_str(text).unwrap();
        let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
        assert!(!ritual.summons.is_empty());
    }
}

#[test]
fn rejects_old_expansion_item_and_duplicate_producer_names() {
    for text in [
        "name='test'\nentries=['a']\n[expansion.a]\ntemplate='t'\ncollection='s.c'\nkey='id'\nitem={target='/x',access='read'}",
        "name='test'\nentries=['a']\n[summon.a]\ncommand=['true']\n[group.a]\nmembers=['a']\noutcomes.ok={all={disposition='resolved'}}",
    ] {
        let value: toml::Value = toml::from_str(text).unwrap();
        assert!(ConsumerRitual::from_authored(&value, "ritual").is_err());
    }
}

#[test]
fn consumer_namespace_reserves_new_sources_and_allows_visit() {
    for name in ["project", "invocation", "expansion"] {
        let text = format!("name='test'\nentries=['{name}']\n[summon.{name}]\ncommand=['true']");
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert!(
            ConsumerRitual::from_authored(&value, "ritual").is_err(),
            "{name}"
        );
    }
    let value: toml::Value =
        toml::from_str("name='test'\nentries=['visit']\n[summon.visit]\ncommand=['true']").unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap();
}

#[test]
fn consumer_summons_refuse_reserved_slot_names() {
    for name in ["state", "iteration", "disposition"] {
        let text = format!(
            "name='test'\nentries=['a']\n[summon.a]\ncommand=['true']\nslots.{name}={{kind='file', path='/out'}}"
        );
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert!(
            ConsumerRitual::from_authored(&value, "ritual").is_err(),
            "{name}"
        );
    }
}
