from pathlib import Path


def must_replace(text: str, old: str, new: str, label: str) -> str:
    if old not in text:
        raise SystemExit(f"missing {label}")
    return text.replace(old, new, 1)

# Preserve the historical 0.2.3 Runtime-source row and keep 0.3.0 for the
# breaking boundary-Summon Ritual surface.
p = Path("crates/giwri-definition/src/document.rs")
text = p.read_text()
marker = "// A named Runtime's optional `source` moves the Ritual surface:"
start = text.index(marker)
end = text.index("// Boundary Summons replace path-shaped", start)
section = text[start:end]
section = must_replace(section, '        "0.3.0",', '        "0.2.3",', "historical schema row")
text = text[:start] + section + text[end:]

t0 = text.index("fn the_schema_table_pins_what_each_authored_version_selects()")
t1 = text.index("    /// Acceptance is `text == SCHEMA_VERSION`", t0)
region = text[t0:t1]
region = must_replace(
    region,
    '                    "0.3.0",\n                    DomainSchemas {\n                        ritual: SchemaVersion {\n                            major: 0,\n                            minor: 2,\n                            patch: 3',
    '                    "0.2.3",\n                    DomainSchemas {\n                        ritual: SchemaVersion {\n                            major: 0,\n                            minor: 2,\n                            patch: 3',
    "schema pin 0.2.3 row",
)
insertion = '''                (
                    "0.3.0",
                    DomainSchemas {
                        ritual: SchemaVersion {
                            major: 0,
                            minor: 3,
                            patch: 0
                        },
                        fault_overlay: SchemaVersion {
                            major: 0,
                            minor: 0,
                            patch: 1
                        },
                        project: SchemaVersion {
                            major: 0,
                            minor: 1,
                            patch: 0
                        },
                    }
                ),
'''
region = must_replace(region, "            ]\n        );", insertion + "            ]\n        );", "schema pin insertion")
region = must_replace(region, "assert_eq!(SCHEMA_TABLE.len(), 6);", "assert_eq!(SCHEMA_TABLE.len(), 7);", "schema table length")
region = must_replace(
    region,
    '''let (first, second, third, fourth, fifth, sixth) = (
            SCHEMA_TABLE[0].1,
            SCHEMA_TABLE[1].1,
            SCHEMA_TABLE[2].1,
            SCHEMA_TABLE[3].1,
            SCHEMA_TABLE[4].1,
            SCHEMA_TABLE[5].1,
        );''',
    '''let (first, second, third, fourth, fifth, sixth, seventh) = (
            SCHEMA_TABLE[0].1,
            SCHEMA_TABLE[1].1,
            SCHEMA_TABLE[2].1,
            SCHEMA_TABLE[3].1,
            SCHEMA_TABLE[4].1,
            SCHEMA_TABLE[5].1,
            SCHEMA_TABLE[6].1,
        );''',
    "schema relation tuple",
)
needle = '''        assert_eq!(
            (fifth.fault_overlay, fifth.project),
            (sixth.fault_overlay, sixth.project),
            "and, again, moves neither of the domains it does not touch"
        );
'''
addition = needle + '''        assert_ne!(
            sixth.ritual, seventh.ritual,
            "boundary Summons are the breaking 0.3.0 Ritual surface"
        );
        assert_eq!(
            (sixth.fault_overlay, sixth.project),
            (seventh.fault_overlay, seventh.project),
            "the boundary-Summon correction moves only the Ritual domain"
        );
'''
region = must_replace(region, needle, addition, "boundary schema relation")
text = text[:t0] + region + text[t1:]
p.write_text(text)

p = Path("crates/giwri-definition/src/ritual.rs")
text = p.read_text()
text = must_replace(text, 'assert_eq!(missing.location(), "ritual.summon.only.command");', 'assert_eq!(missing.location(), "ritual.summon.only");', "missing summon kind location")
text = text.replace('"\\\"read\\\", \\\"edit\\\", \\\"create\\\", \\\"scratch\\\", \\\"effect\\\""', '"\\\"read\\\", \\\"edit\\\", \\\"create\\\", \\\"scratch\\\""', 1)
text = text.replace('DefinitionErrorKind::MissingSlotPath(name("report"))', 'DefinitionErrorKind::MissingCommandSlotPath(name("report"))', 1)

start = text.index("    fn the_effective_ambiguous_retry_follows_declared_authority_unless_overridden()")
end = text.index("\n    #[test]", start)
block = text[start:end]
block = block.replace('        let effect_binding = "binding = [{ kind = \\"effect\\", path = \\"/external/registry\\" }]\\n";\n', "")
block = block.replace('            (effect_binding, &offline, true, AmbiguousRetry::Unsafe),\n', "")
block = block.replace('            (effect_binding, &networked, true, AmbiguousRetry::Unsafe),\n', "")
block = must_replace(
    block,
    '''        let overridden_safe =
            summon(&format!("{effect_binding}ambiguous_retry = \\"safe\\"\\n")).unwrap();
        assert!(overridden_safe.has_external_effect_authority(&offline));
        assert_eq!(
            overridden_safe.effective_ambiguous_retry(&offline),
            AmbiguousRetry::Safe,
            "the explicit declaration wins over Runtime-granted authority just as it does over a binding"
        );''',
    '''        let overridden_safe = summon("ambiguous_retry = \\"safe\\"\\n").unwrap();
        assert!(overridden_safe.has_external_effect_authority(&networked));
        assert_eq!(
            overridden_safe.effective_ambiguous_retry(&networked),
            AmbiguousRetry::Safe,
            "the explicit declaration wins over Runtime-granted authority"
        );''',
    "ambiguous retry override",
)
text = text[:start] + block + text[end:]
old = '''        for disposition in Disposition::ALL {
            let key = disposition.key();
            assert_eq!(
                (key, parsed.successors.contains_key(&disposition)),
                (key, true),
                "every disposition must be authorable"
            );
        }
        assert_eq!(parsed.successors.len(), Disposition::ALL.len());'''
new = '''        for disposition in Disposition::ALL {
            let key = disposition.key();
            let command_authorable = disposition != Disposition::PublishAmbiguous;
            assert_eq!(
                (key, parsed.successors.contains_key(&disposition)),
                (key, command_authorable),
                "the global vocabulary is closed while publish_ambiguous remains Publish-only"
            );
        }
        assert_eq!(parsed.successors.len(), Disposition::ALL.len() - 1);'''
text = must_replace(text, old, new, "disposition vocabulary test")
text = text.replace(
    "Two declarations grant it: an `effect` binding on the Summon, and any\n    /// capability on the **resolved** Runtime definition whose",
    "The implemented grant comes from any capability on the **resolved** Runtime\n    /// definition whose",
    1,
)
p.write_text(text)

p = Path("crates/giwri-definition/src/elaborated_graph.rs")
text = p.read_text()
stale = '''        // An effect binding still grants the authority on its own, with the
        // same effective value.
        let effect_binding = rendered(&graph(&summon(
            "binding = [{ kind = \\"effect\\", path = \\"/external/registry\\" }]\\n",
        )));
        assert!(
            effect_binding.contains(r#""ambiguous_retry":"unsafe""#),
            "the union takes either declaration: {effect_binding}"
        );
'''
text = must_replace(text, stale, "", "elaborated stale effect test")
# The default policy's canonical form now carries the generic seventh terminal
# disposition even though a command cannot author it as a successor route.
anchor = 'r#""skipped":[]}"#'
if anchor in text:
    text = text.replace(anchor, 'r#""skipped":[],"publish_ambiguous":[]}"#', 1)
p.write_text(text)

p = Path("crates/giwri-definition/src/graph_structural.rs")
text = p.read_text()
text = text.replace('                "  { kind = \\"effect\\", path = \\"/app/src/registry\\" },\\n",\n', "", 1)
text = text.replace('"the settled refinement chain composes, and effects address external reality"', '"the settled private-filesystem refinement chain composes"', 1)
p.write_text(text)

p = Path("agent-plans/2026-08-29-boundary-summons-plan.md")
text = p.read_text().replace("**Status:** Not Started", "**Status:** In Progress", 1)
p.write_text(text)
