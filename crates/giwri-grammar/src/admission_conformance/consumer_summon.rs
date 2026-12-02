use giwri_grammar::ConsumerSummon;

#[test]
fn parses_command_and_consumer_control_together() {
    let value: toml::Value = toml::from_str(
        r#"
command = ["cat"]
after = ["prepare"]
[[input]]
from = "prepare.result"
target = "/input"
access = "read"
[slots.result]
kind = "file"
path = "/out"
"#,
    )
    .unwrap();
    let summon = ConsumerSummon::from_authored(&value, "summon.test").unwrap();
    assert_eq!(summon.command, ["cat"]);
    assert_eq!(summon.control.inputs.len(), 1);
    assert_eq!(summon.control.after.len(), 1);
    assert_eq!(summon.slots.len(), 1);
}

#[test]
fn rejects_retired_routing_and_unknown_keys() {
    for extra in ["policy = {}", "route = []", "unknown = true"] {
        let value: toml::Value = toml::from_str(&format!("command = [\"true\"]\n{extra}")).unwrap();
        assert!(ConsumerSummon::from_authored(&value, "summon.test").is_err());
    }
}

#[test]
fn parses_all_summons_in_plan_specimens() {
    for text in [
        include_str!("../../../giwri-cli/tests/fixtures/admission-repair.toml"),
        include_str!("../../../giwri-cli/tests/fixtures/admission-review-loop.toml"),
        include_str!("../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"),
    ] {
        let document: toml::Value = toml::from_str(text).unwrap();
        let summons = document["ritual"]["summon"].as_table().unwrap();
        for (name, value) in summons {
            let summon = ConsumerSummon::from_authored(value, &format!("ritual.summon.{name}"));
            assert!(summon.is_ok(), "{name}: {summon:?}");
        }
    }
}

#[test]
fn boundary_summons_keep_slot_and_command_constraints() {
    for text in [
        "capture = { source = 'external/' }\nslots.snapshot = { kind = 'tree' }",
        "publish = { from = 'build.artifacts', destination = 'dist/' }\nafter = ['build']",
    ] {
        let value: toml::Value = toml::from_str(text).unwrap();
        ConsumerSummon::from_authored(&value, "summon.boundary").unwrap();
    }
    for text in [
        "capture = { source = 'external/' }",
        "publish = { from = 'build.artifacts', destination = 'dist/' }\nruntime = 'default'",
        "command = ['true']\nslots.output = { kind = 'file' }",
    ] {
        let value: toml::Value = toml::from_str(text).unwrap();
        assert!(ConsumerSummon::from_authored(&value, "summon.boundary").is_err());
    }
}
