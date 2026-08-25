from pathlib import Path

p = Path("docs/gather-population-record-encoding.md")
s = p.read_text()

replacements = [
    (
        """resolved
execution_failed
contract_failed
abandoned
skipped
```

This is the vocabulary named by `control-execution-semantics.md` and
`persistence-schema-freeze-requirements.md` §15, spelled exactly as the
authored `policy` classes spell it in
[`authored-surface-schema.md`](authored-surface-schema.md). No sixth class may
be introduced by this encoding.""",
        """resolved
execution_failed
contract_failed
input_conflicted
abandoned
skipped
```

This is the vocabulary named by `control-execution-semantics.md` and
`persistence-schema-freeze-requirements.md` §15, spelled exactly as the
authored `policy` classes spell it in
[`authored-surface-schema.md`](authored-surface-schema.md). No seventh class may
be introduced by this encoding.""",
    ),
    (
        '| `contract_failed` | `input_conflicted` | `{"bindings": [{"from": <input source reference>, "target": <declared target path>}, …]}` |',
        '| `input_conflicted` | `input_conflicted` | `{"bindings": [{"from": <input source reference>, "target": <declared target path>}, …]}` |',
    ),
    (
        """It is a `contract_failed` class because no physical attempt ran and the
failure belongs to the declared contract, not to execution. **[Settled
2026-08-25]** Its evidence lists every conflicting binding (source and target),
because there is no stable ordering rule for choosing one side without
reporting both.""",
        """It is the dedicated top-level `input_conflicted` class, not
`contract_failed`: the conflict is discovered while constructing the
Activation input view, before any Waking exists and therefore before any
process or result contract can fail. Encoding it as `contract_failed` would
collapse a pre-Waking Activation-terminal fact into a Waking-derived failure
class and contradict the settled lifecycle. **[Settled 2026-08-25]** Its
evidence lists every conflicting binding (source and target), because there is
no stable ordering rule for choosing one side without reporting both.""",
    ),
    (
        """- `evidence` carries the retained candidate-slot value for that slot, or `null`
  when no retained candidate value exists.

**[Derived]** Because the slot set comes from the pinned normalized definition""",
        """- `evidence` carries the retained candidate-slot value for that slot, or `null`
  when no retained candidate value exists.

**[Derived]** For an `input_conflicted` member, every declared slot is `null`
in both maps. No `ActivationResolution` exists, and no Waking ran that could
produce candidate-slot evidence. The conflict's semantic detail belongs in
`disposition_detail`; its observation linkage belongs to the authoritative
input-conflict fact referenced by provenance.

**[Derived]** Because the slot set comes from the pinned normalized definition""",
    ),
    (
        """every declared slot is
present in both maps, and the value occupies exactly one of them. The settled
non-duplication rule between candidate evidence and terminal detail""",
        """every declared slot is
present in both maps, and any value that exists occupies exactly one of them;
both may be `null` when no resolution or candidate value exists. The settled
non-duplication rule between candidate evidence and terminal detail""",
    ),
    (
        """Freezing this encoding adds three fixtures to the mapped-expansion/gather
conformance set already required by
[`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md)
readiness criterion 23:

1. both worked examples above reproduce byte-for-byte and digest-for-digest;
2. two populations differing only in observation facts — timestamps, runtime
   UUIDs, executor identity, source site — produce identical bytes, and two
   differing only in member array construction order also produce identical
   bytes;
3. the population is reproduced byte-identically from a provenance manifest
   plus the authoritative record closure it references, with no manifest field
   duplicating a semantic value reference merely to make that possible.""",
        """Freezing this encoding adds four fixtures to the mapped-expansion/gather
conformance set already required by
[`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md)
readiness criterion 23:

1. both worked examples above reproduce byte-for-byte and digest-for-digest;
2. two populations differing only in observation facts — timestamps, runtime
   UUIDs, executor identity, source site — produce identical bytes, and two
   differing only in member array construction order also produce identical
   bytes;
3. the population is reproduced byte-identically from a provenance manifest
   plus the authoritative record closure it references, with no manifest field
   duplicating a semantic value reference merely to make that possible;
4. an `input_conflicted` mapped member encodes with top-level disposition
   `input_conflicted`, its registered conflict detail, and `null` in every
   `resolution` and `evidence` slot; reconstruction requires no `Waking` or
   `WakingResult` because neither exists for this pre-Waking terminal state.""",
    ),
    (
        """registry plus `contract_failed`/`input_conflicted` for the pre-Waking
  conflicting-input-binding case. The `input_conflicted` evidence shape lists""",
        """registry plus the dedicated top-level `input_conflicted` disposition/detail
  for the pre-Waking conflicting-input-binding case. The `input_conflicted` evidence shape lists""",
    ),
]

for old, new in replacements:
    if old not in s:
        raise SystemExit(f"missing expected text: {old[:100]!r}")
    s = s.replace(old, new, 1)

p.write_text(s)
