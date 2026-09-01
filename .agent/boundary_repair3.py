from pathlib import Path

# Continue from the idempotent structural repair.
exec(Path('.agent/boundary_repair2.py').read_text())

p = Path('crates/giwri-definition/src/elaborated_graph.rs')
text = p.read_text()
text = text.replace(
    'r#""execution_failed":[],"input_conflicted":[],"resolved":[],"skipped":[]}"#',
    'r#""execution_failed":[],"input_conflicted":[],"publish_ambiguous":[],"resolved":[],"skipped":[]}"#',
)
start_marker = '        // An effect binding still grants the authority on its own, with the\n'
if start_marker in text:
    start = text.index(start_marker)
    end = text.index('        // The authored ceiling reaches the elaborated Summon', start)
    text = text[:start] + text[end:]
p.write_text(text)

p = Path('crates/giwri-definition/src/ritual.rs')
text = p.read_text()
text = text.replace(
    'assert_eq!(missing.location(), "ritual.summon.only.command");\n        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);',
    'assert_eq!(missing.location(), "ritual.summon.only");\n        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingSummonKind);',
)
text = text.replace(
    'DefinitionErrorKind::MissingSlotPath\n        );',
    'DefinitionErrorKind::MissingCommandSlotPath(name("report"))\n        );',
    1,
)
p.write_text(text)

# The authoritative surface already defines 0.3.0 above this example. Keep the
# command-rich fixture intact for broad coverage while accurately stating that
# it is a 0.3.0 example; the boundary-specific causal example is added in B4.
p = Path('docs/authored-surface-schema.md')
text = p.read_text()
text = text.replace(
    'The worked example below remains an implemented `0.2.3` command-Summon example. The `0.3.0` implementation must regenerate it with the accepted boundary-Summon surface rather than pretending the current parser already accepts that syntax.',
    'The worked example below is an implemented `0.3.0` command-Summon example. A boundary-specific causal Capture/Vigil/Publish example is added separately during the B4 execution-and-inspection reconciliation so this broad command/expansion/Gather fixture remains readable.',
)
text = text.replace('```toml\ngiwri_schema = "0.2.3"', '```toml\ngiwri_schema = "0.3.0"', 1)
p.write_text(text)

# The schema spelling is part of DefinitionText identity, so the fixture pin
# must move with the intentional 0.3.0 authored bytes. Other identities remain
# unchanged unless the targeted suite proves otherwise.
p = Path('crates/giwri-definition/src/document_identity.rs')
text = p.read_text().replace(
    'definition-text:b3:bfc39047c8c66e93b0571d2e366601095d7accee6c07358a8647458cd419a4c3',
    'definition-text:b3:2a6f2eea57d1eaa4db72184967b9ec0b2028935fc67fb12b62e33b81095a02ae',
)
p.write_text(text)
