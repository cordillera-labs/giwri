from pathlib import Path


def replace_if_present(text: str, old: str, new: str) -> str:
    return text.replace(old, new, 1) if old in text else text

# Preserve the historical 0.2.3 Runtime-source row and reserve 0.3.0 for the
# breaking boundary-Summon Ritual surface. This repair is intentionally
# idempotent because earlier interrupted runs applied some but not all edits.
p = Path("crates/giwri-definition/src/document.rs")
text = p.read_text()
marker = "// A named Runtime's optional `source` moves the Ritual surface:"
start = text.index(marker)
end = text.index("// Boundary Summons replace path-shaped", start)
section = text[start:end]
if '        "0.2.3",' not in section:
    section = section.replace('        "0.3.0",', '        "0.2.3",', 1)
text = text[:start] + section + text[end:]

t0 = text.index("fn the_schema_table_pins_what_each_authored_version_selects()")
t1 = text.index("    /// Acceptance is `text == SCHEMA_VERSION`", t0)
region = text[t0:t1]
region = replace_if_present(
    region,
    '                    "0.3.0",\n                    DomainSchemas {\n                        ritual: SchemaVersion {\n                            major: 0,\n                            minor: 2,\n                            patch: 3',
    '                    "0.2.3",\n                    DomainSchemas {\n                        ritual: SchemaVersion {\n                            major: 0,\n                            minor: 2,\n                            patch: 3',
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
if region.count('                    "0.3.0",') == 0:
    region = region.replace("            ]\n        );", insertion + "            ]\n        );", 1)
region = region.replace("assert_eq!(SCHEMA_TABLE.len(), 6);", "assert_eq!(SCHEMA_TABLE.len(), 7);")
region = replace_if_present(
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
)
if "sixth.ritual, seventh.ritual" not in region:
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
    if needle not in region:
        raise SystemExit("missing boundary schema relation anchor")
    region = region.replace(needle, addition, 1)
text = text[:t0] + region + text[t1:]
p.write_text(text)

p = Path("crates/giwri-definition/src/ritual.rs")
text = p.read_text()
text = replace_if_present(
    text,
    'assert_eq!(missing.location(), "ritual.summon.only.command");',
    'assert_eq!(missing.location(), "ritual.summon.only");',
)
text = text.replace(
    '"\\\"read\\\", \\\"edit\\\", \\\"create\\\", \\\"scratch\\\", \\\"effect\\\""',
    '"\\\"read\\\", \\\"edit\\\", \\\"create\\\", \\\"scratch\\\""',
)
text = text.replace(
    'DefinitionErrorKind::MissingSlotPath(name("report"))',
    'DefinitionErrorKind::MissingCommandSlotPath(name("report"))',
)

start = text.index("    fn the_effective_ambiguous_retry_follows_declared_authority_unless_overridden()")
end = text.index("\n    #[test]", start)
new_block = '''    fn the_effective_ambiguous_retry_follows_declared_authority_unless_overridden() {
        let inert = "binding = [{ kind = \\"create\\", path = \\"/dist/\\" }]\\n";
        let offline = RuntimeDefinition::default();
        let networked = RuntimeDefinition {
            capabilities: vec![Capability::Network],
            env: BTreeMap::new(),
            secrets: Vec::new(),
            source: None,
        };

        for (body, runtime, authority, expected) in [
            ("", &offline, false, AmbiguousRetry::Safe),
            (inert, &offline, false, AmbiguousRetry::Safe),
            ("timeout = \\"5m\\"\\n", &offline, false, AmbiguousRetry::Safe),
            ("", &networked, true, AmbiguousRetry::Unsafe),
        ] {
            let parsed = summon(body).unwrap();
            assert_eq!(
                (body, parsed.has_external_effect_authority(runtime)),
                (body, authority)
            );
            assert_eq!(
                (body, parsed.effective_ambiguous_retry(runtime)),
                (body, expected)
            );
        }

        let overridden_safe = summon("ambiguous_retry = \\"safe\\"\\n").unwrap();
        assert!(overridden_safe.has_external_effect_authority(&networked));
        assert_eq!(
            overridden_safe.effective_ambiguous_retry(&networked),
            AmbiguousRetry::Safe,
            "the explicit declaration wins over Runtime-granted authority"
        );

        let overridden_unsafe = summon("ambiguous_retry = \\"unsafe\\"\\n").unwrap();
        assert!(!overridden_unsafe.has_external_effect_authority(&offline));
        assert_eq!(
            overridden_unsafe.effective_ambiguous_retry(&offline),
            AmbiguousRetry::Unsafe
        );
        assert_eq!(
            overridden_unsafe.effective_ambiguous_retry(&networked),
            AmbiguousRetry::Unsafe
        );
        assert!(!offline.grants_external_effect());
        assert!(networked.grants_external_effect());
    }
'''
text = text[:start] + new_block + text[end:]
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
text = replace_if_present(text, old, new)
text = text.replace(
    "Two declarations grant it: an `effect` binding on the Summon, and any\n    /// capability on the **resolved** Runtime definition whose",
    "The implemented grant comes from any capability on the **resolved** Runtime\n    /// definition whose",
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
text = text.replace(stale, "")
anchor = 'r#""skipped":[]}"#'
if anchor in text:
    text = text.replace(anchor, 'r#""skipped":[],"publish_ambiguous":[]}"#', 1)
p.write_text(text)

p = Path("crates/giwri-definition/src/graph_structural.rs")
text = p.read_text()
text = text.replace('                "  { kind = \\"effect\\", path = \\"/app/src/registry\\" },\\n",\n', "")
text = text.replace(
    '"the settled refinement chain composes, and effects address external reality"',
    '"the settled private-filesystem refinement chain composes"',
)
p.write_text(text)

p = Path("agent-plans/2026-08-29-boundary-summons-plan.md")
text = p.read_text().replace("**Status:** Not Started", "**Status:** In Progress", 1)
p.write_text(text)
