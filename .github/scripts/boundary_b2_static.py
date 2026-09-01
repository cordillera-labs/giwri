from pathlib import Path
import subprocess


def replace_once(text: str, old: str, new: str) -> str:
    if old not in text:
        raise RuntimeError(f"missing anchor: {old[:100]!r}")
    return text.replace(old, new, 1)

# Red tests first.
p = Path("crates/giwri-definition/src/graph_structural.rs")
text = p.read_text()
anchor = "    /// A producer whose slot a consumer wires from. Both Summons declare a\n"
tests = r'''    #[test]
    fn capture_may_be_an_entry_or_a_later_causal_observation_and_publish_routes_control() {
        let source = concat!(
            "entries = [\"initial\"]\n",
            "[ritual.summon.initial]\n",
            "capture = { source = \"src\" }\n",
            "slots.snapshot = { kind = \"tree\" }\n",
            "policy.resolved = [\"work\"]\n",
            "[ritual.summon.work]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"initial.snapshot\", target = \"/src\", access = \"read\" }]\n",
            "slots.out = { path = \"/out\", kind = \"file\" }\n",
            "policy.resolved = [\"refresh\"]\n",
            "[ritual.summon.refresh]\n",
            "capture = { source = \"src\" }\n",
            "slots.snapshot = { kind = \"tree\" }\n",
            "policy.resolved = [\"publish\"]\n",
            "[ritual.summon.publish]\n",
            "publish = { from = \"work.out\", destination = \"dist/out\" }\n",
            "policy.resolved = [\"done\"]\n",
            "policy.publish_ambiguous = [\"diagnose\"]\n",
            "[ritual.summon.done]\n",
            "command = [\"true\"]\n",
            "after = [\"publish\"]\n",
            "[ritual.summon.diagnose]\n",
            "command = [\"true\"]\n",
            "after = [\"publish\"]\n"
        );
        let validated = validate(source).expect("boundary Summons participate in ordinary declared topology");
        assert!(validated.entries().contains(&name("initial")));
        assert!(validated.edges().iter().any(|edge| edge.producer == name("work") && edge.consumer == name("publish")));
        assert_eq!(
            validated.policy(&name("publish")).unwrap().successors(Disposition::PublishAmbiguous),
            &[name("diagnose")]
        );
    }

    #[test]
    fn publish_ambiguous_may_not_automatically_route_to_another_publish() {
        let error = validate(concat!(
            "entries = [\"make\"]\n",
            "[ritual.summon.make]\n",
            "command = [\"true\"]\n",
            "slots.out = { path = \"/out\", kind = \"file\" }\n",
            "policy.resolved = [\"first\"]\n",
            "[ritual.summon.first]\n",
            "publish = { from = \"make.out\", destination = \"a/out\" }\n",
            "policy.publish_ambiguous = [\"second\"]\n",
            "[ritual.summon.second]\n",
            "publish = { from = \"make.out\", destination = \"b/out\" }\n"
        ))
        .expect_err("an ambiguous publication cannot trigger another publication automatically");
        assert_eq!(error.location(), "ritual.summon.first.policy.publish_ambiguous");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::PublishAmbiguousCannotRepublish(name("second"))
        );
    }

    #[test]
    fn boundary_summons_are_not_v1_expansion_templates() {
        for (template_body, name_value) in [
            ("capture = { source = \"src\" }\nslots.result = { kind = \"tree\" }\n", "capture-template"),
            ("publish = { from = \"list.items\", destination = \"dist\" }\n", "publish-template"),
        ] {
            let source = format!(
                concat!(
                    "entries = [\"list\"]\n",
                    "[ritual.summon.list]\n",
                    "command = [\"true\"]\n",
                    "slots.items = {{ path = \"/items\", kind = \"collection\" }}\n",
                    "[ritual.summon.{0}]\n",
                    "{1}",
                    "[ritual.expansion.runs]\n",
                    "template = \"{0}\"\n",
                    "collection = \"list.items\"\n",
                    "key = \"k\"\n",
                    "item = {{ target = \"/item\", access = \"read\" }}\n"
                ),
                name_value, template_body
            );
            let error = validate(&source).expect_err("V1 expansion templates are Waking-producing command Summons");
            assert_eq!(error.location(), "ritual.expansion.runs.template");
            assert_eq!(
                error.kind(),
                &GraphErrorKind::BoundarySummonIsExpansionTemplate(name(name_value))
            );
        }
    }

'''
if "capture_may_be_an_entry_or_a_later_causal_observation_and_publish_routes_control" not in text:
    text = replace_once(text, anchor, tests + anchor)
p.write_text(text)
subprocess.run(["cargo", "+stable", "fmt", "--all"], check=True)
red = subprocess.run(["cargo", "+stable", "test", "-p", "giwri-definition", "graph_structural::tests::"], text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
print(red.stdout)
if red.returncode == 0:
    raise RuntimeError("B2 static tests unexpectedly passed before implementation")

# Implement the two graph restrictions the red tests name.
p = Path("crates/giwri-definition/src/graph_error.rs")
text = p.read_text()
text = replace_once(
    text,
    "    /// An expansion template must be a declared Summon.\n    TemplateIsNotASummon(Name),\n",
    "    /// An expansion template must be a declared Summon.\n    TemplateIsNotASummon(Name),\n    /// V1 mapped expansion requires a Waking-producing command template.\n    BoundarySummonIsExpansionTemplate(Name),\n    /// An ambiguous Publish is an operator-facing stop, never automatic re-publication.\n    PublishAmbiguousCannotRepublish(Name),\n",
)
text = replace_once(
    text,
    "            Self::TemplateIsNotASummon(template) => {\n                write!(\n                    f,\n                    \"expansion template '{template}' is not a declared Summon\"\n                )\n            }\n",
    "            Self::TemplateIsNotASummon(template) => {\n                write!(\n                    f,\n                    \"expansion template '{template}' is not a declared Summon\"\n                )\n            }\n            Self::BoundarySummonIsExpansionTemplate(template) => write!(\n                f,\n                \"boundary Summon '{template}' creates no Waking and cannot be a V1 mapped-expansion template\"\n            ),\n            Self::PublishAmbiguousCannotRepublish(successor) => write!(\n                f,\n                \"publish_ambiguous cannot automatically activate Publish Summon '{successor}'; operator-directed recovery must decide any later publication\"\n            ),\n",
)
p.write_text(text)

p = Path("crates/giwri-definition/src/graph_structural.rs")
text = p.read_text()
text = replace_once(
    text,
    "        if !ritual.summons.contains_key(&expansion.template) {\n            return Err(GraphError::new(\n                format!(\"ritual.expansion.{name}.template\"),\n                GraphErrorKind::TemplateIsNotASummon(expansion.template.clone()),\n            ));\n        }\n\n        let location = format!(\"ritual.expansion.{name}.collection\");\n",
    "        if !ritual.summons.contains_key(&expansion.template) {\n            return Err(GraphError::new(\n                format!(\"ritual.expansion.{name}.template\"),\n                GraphErrorKind::TemplateIsNotASummon(expansion.template.clone()),\n            ));\n        }\n        if ritual.summons[&expansion.template].boundary().is_some() {\n            return Err(GraphError::new(\n                format!(\"ritual.expansion.{name}.template\"),\n                GraphErrorKind::BoundarySummonIsExpansionTemplate(expansion.template.clone()),\n            ));\n        }\n\n        let location = format!(\"ritual.expansion.{name}.collection\");\n",
)
old = """                if templates.contains(successor) {
                    return Err(GraphError::new(
                        location,
                        GraphErrorKind::SuccessorIsAnExpansionTemplate(successor.clone()),
                    ));
                }
"""
new = old + """                if matches!(summon.boundary(), Some(BoundarySummon::Publish(_)))
                    && *disposition == Disposition::PublishAmbiguous
                    && ritual.summons[successor].boundary().is_some_and(|boundary| matches!(boundary, BoundarySummon::Publish(_)))
                {
                    return Err(GraphError::new(
                        location,
                        GraphErrorKind::PublishAmbiguousCannotRepublish(successor.clone()),
                    ));
                }
"""
text = replace_once(text, old, new)
p.write_text(text)

subprocess.run(["cargo", "+stable", "fmt", "--all"], check=True)
subprocess.run(["cargo", "+stable", "test", "-p", "giwri-definition", "graph_structural::tests::"], check=True)
