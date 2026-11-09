# Gather population record encoding

> **ACCEPTED FREEZE — accepted 2026-08-25.**
> This document defines the exact canonical runtime `GatherPopulation` record
> encoding. It is normative; changing any frozen decision requires a new digest
> derivation context, never a silent reuse of `giwri:v1:gather-population`.
> Milestone 4 may persist population bytes only under this accepted contract.
> It supersedes the earlier non-normative sketch.

The semantics this encoding serves are settled elsewhere and are not reopened
here: the ontology is in
[`gather-projection-and-materialization-semantics.md`](gather-projection-and-materialization-semantics.md),
the control commitments are in
[`control-execution-semantics.md`](control-execution-semantics.md), the authored
surface is in [`authored-surface-schema.md`](authored-surface-schema.md), and
the persistence obligations are
[`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md)
§6 and §15. This document adds no semantics. It fixes bytes for semantics
already decided, precisely enough that two independent implementations produce
byte-identical records and therefore the same content identity.

**Boundary-Summon reconciliation (2026-08-29).**
[`boundary-summon-semantics.md`](boundary-summon-semantics.md) adds the generic
Activation terminal outcome `publish_ambiguous` for Publish boundary Summons.
That does **not** alter this schema-1 encoding. This document's six-value
`disposition` vocabulary remains byte-for-byte frozen. Before a Capture or
Publish boundary Summon may be used as an expansion template, implementation
must either prohibit that use or deliberately introduce a new population
layout/digest context capable of representing every terminal outcome of that
template. No seventh disposition may be inserted into schema 1 under the
existing digest domain.

## Marking convention

Every decision below is marked:

- **[Derived]** — the decision follows from a settled document or from the
  implemented encoder conventions, and is stated here rather than chosen here.
- **[Settled]** — the decision is part of this accepted freeze; the date of
  acceptance is recorded with the marker where the decision originated in the
  review process.

Earlier drafts used **[Proposed]** for choices awaiting project review. All such
choices were accepted on 2026-08-25 and are now marked **[Settled 2026-08-25]**.
A settled decision is no longer open to drive-by reversal and changes only the
way any other frozen decision changes.

Nothing in this document is a silent invention: an unmarked statement is
descriptive prose about a marked decision.

## Encoding contract inherited from requirement 6

**[Derived]** A `GatherPopulation` is a structured canonical semantic value. It
encodes as RFC 8785 canonical JSON (JCS) and is digested with BLAKE3 in
key-derivation mode under the reserved `gather-population` domain. The
implemented encoder is `crates/giwri-domain/src/canonical_json.rs`; the
domain and its context string already exist in
`crates/giwri-domain/src/digest.rs` and require no addition.

**[Settled 2026-08-25]** The workspace has exactly one JCS encoder, ever: the
`CanonicalJson` implementation above. No crate may introduce a second RFC 8785
implementation, in whole or in part, for any record family — identity bytes
that drift between two encoders are undetectable until they disagree. The
population-record encoder is implemented in its own dedicated crate that
depends on both `giwri-domain` (digest domains, identity types) and
`giwri-definition` (`CanonicalJson`), rather than moving `canonical_json.rs`
into `giwri-domain`: the separate crate keeps each existing crate's
responsibility narrow and couples the population encoding to exactly the two
things it actually needs.

**[Revised 2026-09-17]** The paragraph above rests on a premise that no longer
holds: `giwri-definition` has ceased to exist. It held three unrelated
responsibilities — the parser for the authored files, the elaboration of a
parsed Ritual, and the JCS encoder every record in the system is identified by
— and was divided by responsibility into `giwri-grammar` and `giwri-ritual`,
with the encoder moved down into `giwri-domain`, which is now chartered for
"the recorded nouns, the invariants that hold them true, **and the canonical
bytes they are identified by**" (`docs/technical-spec.md`, "Crates"). The
encoder's home is therefore `giwri-domain`, and the dedicated population-record
encoder crate depends on `giwri-domain` alone — for its digest domains, its
identity types, and `CanonicalJson` together. That is strictly narrower
coupling than the two-crate edge this decision chose, so the reasoning that
produced it is preserved rather than overturned. The one-encoder law above is
untouched, and is easier to hold from the bottom crate than from a middle one.

Consequences that this document does not restate individually:

- object members are ordered by member name compared as UTF-16 code units;
- strings use RFC 8785 minimal escaping;
- numbers use the RFC 8785 (ECMAScript) number-to-string algorithm;
- non-finite numbers cannot occur, because every number in this record is
  either an exact integer produced by the engine or a finite number that was
  already admitted when the collection it came from was recorded (see
  [Numbers](#numbers));
- duplicate member names are impossible;
- there is no insignificant whitespace anywhere in the encoded bytes.

## The record

### Root object

**[Derived]** The root object has exactly two members. Both are always present.

| Member | Type | Meaning |
| --- | --- | --- |
| `member` | array of member objects | the exhaustive authoritative membership |
| `schema` | integer | the record layout version, `1` |

**[Derived]** `schema` is the record-layout marker, following the convention
that every canonical record carries its layout version *inside* the digested
bytes (`document_normalization.rs`, `tree.rs`). It is not the authored
`giwri_schema` and not any per-domain surface version: no authored surface
version participates in population identity, because the population is a
runtime semantic value rather than an authored document.

**[Settled 2026-08-25]** The constant is a **population-record-family constant**, not the
`CANONICAL_RECORD_SCHEMA` of the definition-normalization records. The
precedent is `tree.rs`, whose `TREE_RECORD_SCHEMA` is its own constant at the
same value `1`. Record families must be able to move layout versions
independently; sharing one constant would renumber every population record
whenever a definition record's layout changed.

**[Settled 2026-08-25]** `member` is always present, including for a zero-cardinality
population, which encodes as `{"member":[],"schema":1}`. This deliberately
diverges from the definition-normalization rule that empty collections are
absent. That rule exists so that an author's omission stays distinguishable
from an author's explicit empty list; here there is no author and no omission,
and the exhaustive enumeration is the whole content of the record. A
zero-cardinality population is a valid complete population
(`persistence-schema-freeze-requirements.md` §15) and must have exactly one
representation.

**[Settled 2026-08-25]** No derivable aggregate is serialized. There is no `cardinality`
member and no disposition-count member. Cardinality is the length of `member`;
disposition counts are obtained by counting. Serializing a derivable aggregate
would create a second representation of one fact and admit byte sequences whose
aggregate contradicts their enumeration; the record would then need a validity
rule that the encoding itself could otherwise guarantee. Consumers that want
counts bind a projection carrying them, which is where
`persistence-schema-freeze-requirements.md` §15 already places counts.

### Member object

**[Derived]** Every authoritative member appears exactly once. Every member
object carries **all six** members below, always, with an explicit JSON `null`
where a value does not exist. Nothing is elided for compactness, so a member's
encoding never depends on its disposition — the same rule `tree.rs` states for
tree entries.

| Member | Type | Meaning |
| --- | --- | --- |
| `disposition` | string | terminal disposition class, closed vocabulary |
| `disposition_detail` | object or `null` | registered typed terminal detail |
| `evidence` | object | retained candidate value per declared template slot |
| `item` | any canonical JSON value | the mapped semantic collection element |
| `key` | string or `null` | the declared mapped key |
| `resolution` | object | `ActivationResolution` value per declared template slot |

Encoded member order is therefore always `disposition`,
`disposition_detail`, `evidence`, `item`, `key`, `resolution`.

#### `key`

**[Derived]** The mapped key when the expansion site declares `key`, and JSON
`null` when it does not. Declared mapped keys are unique within a recorded
expansion membership, and duplicates fail the expansion before mapped children
become eligible, so `key` is either absent from the whole population or a
distinct string on every member of it.

**[Settled 2026-08-25]** The key is the JSON string found at the item member
named by the expansion site's `key` declaration, carried verbatim. A non-string
value at that member is a membership-record validation failure, not a value
coerced to a string at encoding time.

#### `item`

**[Derived]** The mapped semantic collection element that drove this member's
Activation. The total population must retain enough semantic item information
to identify what was evaluated even when no successful output exists.

**[Settled 2026-08-25]** The item is **inlined as its canonical JSON value**, not
referenced by digest. This follows from the frozen domain list rather than from
preference: a collection element is not itself a value of any reserved digest
domain. `collection-value` identifies a whole recorded collection, and no
element domain exists; referencing an element by digest would therefore require
adding a digest domain, which is a larger change than this freeze may make.
Inlining is also exact — the element already exists as canonical JSON inside
the JCS-encoded collection value, so its canonical sub-encoding is reproducible
without re-canonicalization ambiguity.

#### `disposition`

**[Derived]** Exactly one of the frozen schema-1 vocabulary:

```text
resolved
execution_failed
contract_failed
input_conflicted
abandoned
skipped
```

This is the population vocabulary frozen on 2026-08-25 and spelled exactly as
the corresponding command-Summon policy classes. No seventh class may be
introduced by this encoding. In particular, the later generic boundary outcome
`publish_ambiguous` is **not** silently legal here; representing it requires a
new population layout/digest context if boundary Publish templates are ever
allowed.

**[Derived]** `pending` cannot appear. `pending` is the absence of a
disposition record, never a disposition value, and a Gather closes only when
every authoritative member is terminal under the population schema governing
that expansion.

**[Derived]** The member carries the terminal class only. The wall-clock
timestamp at which the authoritative disposition record was observed stays in
provenance.

#### `disposition_detail`

**[Derived]** JSON `null` when `disposition` is `resolved`. An object otherwise:
every non-`resolved` disposition carries a structured detail record with a
registered detail code and typed terminal evidence where applicable.

**[Settled 2026-08-25]** The detail envelope is fixed as exactly two always-present
members:

| Member | Type | Meaning |
| --- | --- | --- |
| `code` | string | the registered detail code |
| `terminal_evidence` | object or `null` | the code's typed evidence, `null` when the code carries none |

**[Derived]** Detail codes are registered and versioned with the schema, never
free text.

**[Settled 2026-08-25]** The V1 registry is frozen as the following closed
table. Every code names a condition the settled documents already describe;
none is a new engine behaviour. Widening the registry with a new code is not a
layout change (see [Versioning and evolution](#versioning-and-evolution));
changing a listed code's evidence shape is.

| Disposition | Code | `terminal_evidence` |
| --- | --- | --- |
| `execution_failed` | `nonzero_exit` | `{"exit_code": <integer>}` |
| `execution_failed` | `signalled` | `{"signal": <integer>}` |
| `execution_failed` | `timeout` | `null` |
| `execution_failed` | `spawn_failed` | `null` |
| `contract_failed` | `slot_missing` | `{"slot": <declared slot name>}` |
| `contract_failed` | `slot_kind_mismatch` | `{"slot": <declared slot name>}` |
| `contract_failed` | `slot_adapter_failed` | `{"slot": <declared slot name>}` |
| `input_conflicted` | `input_conflicted` | `{"bindings": [{"from": <input source reference>, "target": <declared target path>}, …]}` |
| `abandoned` | `ambiguous_retry_unsafe` | `null` |
| `abandoned` | `retry_limit_exhausted` | `null` |
| `skipped` | `upstream_not_activated` | `null` |

`input_conflicted` is the pre-Waking case where the member's declared input
contract cannot be satisfied: assembled bindings present conflicting overlaps
or divergent immutable values that require explicit workflow reconciliation
([`roadmap.md`](roadmap.md) Milestone 2 fan-in,
[`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md)
readiness criteria — conflicts are rejected before Waking, never merged).
It is the dedicated top-level `input_conflicted` class, not
`contract_failed`: the conflict is discovered while constructing the
Activation input view, before any Waking exists and therefore before any
process or result contract can fail. Encoding it as `contract_failed` would
collapse a pre-Waking Activation-terminal fact into a Waking-derived failure
class and contradict the settled lifecycle. **[Settled 2026-08-25]** Its
evidence lists every conflicting binding (source and target), because there is
no stable ordering rule for choosing one side without reporting both.

**[Derived]** `terminal_evidence` must not restate a declared-slot candidate
value that already appears in `evidence`, merely because that value informed
the classification. Candidate-slot evidence and terminal-detail evidence are
distinct layers.

#### `resolution` and `evidence`

**[Derived]** Both are objects keyed by **declared template slot name**, and
both are **exhaustive** over the slot set declared by the mapped Summon
template in the pinned normalized definition. Every declared slot name is
present in both objects on every member. A slot with no value is JSON `null`,
never an omitted key. A template declaring no slots yields `{}` for both.

- `resolution` carries the member's `ActivationResolution` value for that slot,
  or `null` when that slot did not participate in an `ActivationResolution`.
- `evidence` carries the retained candidate-slot value for that slot, or `null`
  when no retained candidate value exists.

**[Derived]** For an `input_conflicted` member, every declared slot is `null`
in both maps. No `ActivationResolution` exists, and no Waking ran that could
produce candidate-slot evidence. The conflict's semantic detail belongs in
`disposition_detail`; its observation linkage belongs to the authoritative
input-conflict fact referenced by provenance.

**[Derived]** Because the slot set comes from the pinned normalized definition
rather than from what each member happened to produce, both objects have
identical member names on every member of a population, and two implementations
cannot disagree about which keys exist.

**[Derived]** A slot is never non-`null` in both objects for the same member.
`resolution` and `evidence` are a partition of per-slot values by outcome
status, not two independent maps that happen to share keys: a value that became
the `ActivationResolution` is the authoritative output and is reported as the
resolution; `evidence` reports retained candidate values that did **not** become
authoritative outputs. In particular, a `resolved` member has `null` at every
`evidence` slot. The partition is exhaustive and non-overlapping by the same
settled definition that makes the slot set itself exhaustive
(`gather-projection-and-materialization-semantics.md`): every declared slot is
present in both maps, and any value that exists occupies exactly one of them;
both may be `null` when no resolution or candidate value exists. The settled
non-duplication rule between candidate evidence and terminal detail
(`persistence-schema-freeze-requirements.md` §15) reinforces the same
principle across layers; here the argument is narrower, following from what
"candidate" means rather than from cross-layer discipline.

## Ordering

**[Derived]** Object member order everywhere is RFC 8785's rule and is not
restated per object.

**[Settled 2026-08-25]** The `member` array is ordered by the **canonical JSON
bytes of the whole member object**, compared bytewise ascending. Byte-identical members
are retained with their multiplicity; only their relative order is
indistinguishable, and it cannot affect the encoding.

This is exactly the existing `canonical_set` discipline in
`document_normalization.rs` with deduplication removed, because duplicate
membership is legal and semantically meaningful (`persistence-schema-freeze-requirements.md`
§15: mapped occurrence identity is distinct from content equality, and
duplicate values are valid).

One rule covers keyed and unkeyed populations alike. The alternative considered
was a key-major order for keyed populations and member-bytes order otherwise;
that is two rules with a discriminator, and it buys only human legibility of
the array order, which carries no meaning. See
[Settled decisions](#settled-decisions-formerly-open-before-freeze).

**[Settled 2026-08-25]** Array order is a canonicalization discipline and is
**not** semantic. No ordinal, scheduler order, or source collection index appears in
the record, so a downstream consumer cannot recover source order from the
population and must not attempt to infer it from array position. A workflow for
which collection order is genuinely semantic represents that order **inside the
mapped item** — an item member carrying its own index — which is authorable
today and makes the ordering fact explicit, projectable, and correctly
reuse-affecting.

This resolves the ordinal question that
[`gather-projection-and-materialization-semantics.md`](gather-projection-and-materialization-semantics.md)
left to Milestone 4 in the direction that document names as preferred: ordinary
source/scheduler ordinal is provenance-only and does not enter semantic
population content.

## How values are referenced

**[Derived]** Engine-known immutable semantic values are referenced by
`ContentDigest`, rendered as the canonical string form
`<domain>:<algorithm>:<hex>` — for example
`file-content:b3:296091c5…`. The algorithm token is `b3` and the digest is
exactly 64 lowercase hexadecimal characters, per `ContentDigest`'s implemented
rendering and parsing in `crates/giwri-domain/src/digest.rs`. (The earlier sketch
wrote `blake3:` in its illustrations; that spelling does not parse.)

**[Derived]** The legal digest domain for a slot value follows the slot's
declared kind in [`authored-surface-schema.md`](authored-surface-schema.md):

| Declared slot kind | Legal digest domain |
| --- | --- |
| `file` | `file-content` |
| `tree` | `tree` |
| `collection` | `collection-value` |

That table is frozen for schema 1. Schema 2 additionally permits a declared
`json` slot, whose selected value reference uses the existing `json-value`
digest domain:

| Schema-2 slot kind | Legal digest domain |
| --- | --- |
| `json` | `json-value` |

This additive schema-2 mapping does not admit JSON slots into schema 1. A value
whose rendered domain does not match its slot's declared kind is a malformed
record; encoders must refuse it and readers must reject it.

**[Derived]** A digest in this record is engine-side durable history and does
not weaken the rule that workflow code never dereferences CAS identities. That
rule governs the workflow-facing materialization boundary, where a consumer
binds a projected Gather output through ordinary `input` and GIWRI materializes
it into that consumer's private execution view.

**[Derived]** Retention and residency administration never rewrite these
references. Archive, Evict, or Reclaim may change where or whether payload bytes
remain physically resident; the logical content reference and the already
recorded population identity do not change. Physical unavailability is storage
state, not retroactive semantic absence.

## Numbers

**[Derived]** Number representation defers entirely to RFC 8785 and the
`exact_integer` discipline: an integer outside ±(2^53 − 1) has no exact IEEE-754
double representation and is refused at construction rather than silently
rounded.

**[Settled 2026-08-25]** Every number this record can contain is an integer and must be
constructed through the exact-integer path. The only numbers the pinned layout
admits are `schema` and whatever integers a registered `terminal_evidence`
shape declares (for example a process exit code). Non-integer numbers may
appear inside `item`, because an item is an arbitrary canonical JSON value
carried verbatim from a recorded collection; such values were already refused
at collection-record time if non-finite, so no additional rule is required
here.

## Identity

**[Derived]** The population's content identity is

```text
ContentDigest::compute(DigestDomain::GatherPopulation, canonical_bytes)
```

which is BLAKE3 in key-derivation mode under the context
`giwri:v1:gather-population`, over the exact JCS bytes of the root object with
no trailing newline and no framing.

**[Derived]** Equal canonical content converges to one identity. Two distinct
expansion sites, or two visits to one site, that produce the same canonical
population converge intentionally. A digest match is ordinary convergence; a
digest collision between different canonical values is an integrity failure and
must never silently collapse them.

## What the record deliberately does not carry

**[Derived]** The following are provenance by default and are excluded from
population content. Their presence would prevent semantically identical
populations from converging.

- runtime observation identities: `ExpansionInstanceId`, `MappedOccurrenceId`,
  `ActivationId`, `WakingId`, `WakingResult` identity, `ExecutionContinuation`
  identity;
- the authored expansion-site name and the Ritual/GraphInstance it ran under;
- the provenance manifest's UUIDv7 — the association is one-way,
  `manifest -> GatherPopulation`, and reverse lookup is a derived index;
- wall-clock timestamps, durations, and any chronology fact;
- executor identity (`ExecutorInstanceId`), actor/origin identity, scheduler
  order, retry counts, attempt counts;
- ordinal or source collection index (see [Ordering](#ordering));
- physical placement: `StorageObjectId`, residency, replication, or archive
  state.

**[Derived]** A workflow may deliberately project observation identity, source
linkage, or timing when those are themselves experimental input. That explicit
projection correctly changes downstream semantic identity. These facts are
never ambient population context.

## Expansion sites are not cross-wired, and not by embedded site identity

The record carries no expansion-site identity, and this is a settled
requirement rather than an omission
(`persistence-schema-freeze-requirements.md` §15;
`gather-projection-and-materialization-semantics.md`, "Semantic population and
provenance are different identity layers"). Cross-wiring between sites is
prevented structurally, at three points, none of which needs site identity
inside the digested bytes:

1. **Authoring.** A Gather names the Expansion population it projects, not
   merely the reusable template Summon. The same template used by several
   expansion sites yields several Expansions and several Gathers, each
   observing exactly one authoritative membership.
2. **Observation.** A projection is computed from one `ExpansionInstance`'s
   terminal membership. The provenance manifest records which instance at which
   authored site was observed and authoritatively references the resulting
   population content identity.
3. **Consumption.** A downstream Summon binds a named Gather output through
   ordinary `input`. It never addresses a population by digest, so it cannot
   reach a population that its declared producer did not project.

Two sites whose populations are byte-identical converging to one content
identity is therefore the intended behaviour, not a cross-wiring hazard: the
value is the same value, and which observations produced it remains fully
recoverable from the manifests that reference it.

## Versioning and evolution

**[Derived]** Changing any decision in this document changes the canonical
encoding of the domain and therefore requires a **new digest derivation
context**, never a silent reuse of `giwri:v1:gather-population`. The `v1`
component of a context string versions that domain's canonicalization contract.

**[Settled 2026-08-25]** A second population record layout is introduced append-only, by
the same posture the `giwri_schema` discussion takes for authored surfaces:

- the new layout is written under a new derivation context — `giwri:v2:gather-population`
  — and a new `DigestDomain` variant with a distinct domain token, so a v1 and a
  v2 record can never collide into one identity and a stored v1 digest string
  remains parseable and verifiable forever;
- the v1 encoder is retained, not edited. Old records remain interpretable and
  re-verifiable, per readiness criteria in the persistence freeze;
- the `schema` member inside the new layout's bytes is `2`. It is redundant with
  the domain token by construction and is retained anyway, so a record is
  self-describing when read without its digest;
- no record is rewritten and no digest is migrated. A population recorded under
  v1 keeps its v1 identity; only populations observed after the change encode
  under v2;
- a reader that encounters a `schema` value it does not implement refuses the
  record. It does not ignore unknown members, because every member of this
  layout participates in identity and skipping one would silently accept a
  record it cannot verify.

**[Settled 2026-08-25]** Adding a member, removing a member, changing the member array's
sort rule, changing a slot map's exhaustiveness, adding a disposition class, or
changing the digest rendering are all layout changes in this sense. Adding a
**detail code** to the registered `disposition_detail` registry is not, provided
the envelope is unchanged; the registry is versioned with the schema and a
record naming an unregistered code is malformed under the layout that reads it.

The later `publish_ambiguous` decision is therefore exactly the kind of change
this section anticipated: it is a generic Activation-vocabulary widening, but
it may enter Gather population content only through an explicit new population
layout if boundary Publish templates are allowed. Schema 1 stays immutable.

## Worked example

A three-member keyed population from an expansion site declaring
`key = "scenario_id"`, whose template Summon declares two slots, `log`
(`kind = "file"`) and `result` (`kind = "collection"`). One member resolved, one
failed execution with a retained log, one was skipped because its upstream did
not activate.

The digests below are well-formed placeholders standing in for real content
identities; the population digest at the end is computed over the exact bytes
shown.

Pretty-printed for reading only — the pretty form is not canonical and is never
digested:

```json
{
  "member": [
    {
      "disposition": "execution_failed",
      "disposition_detail": {
        "code": "nonzero_exit",
        "terminal_evidence": { "exit_code": 2 }
      },
      "evidence": {
        "log": "file-content:b3:40cd7d7369b3051d5699ec9e2cfdf28bb145cdd0a616e392aad9e0731120df18",
        "result": null
      },
      "item": { "input": "b.json", "scenario_id": "beta" },
      "key": "beta",
      "resolution": { "log": null, "result": null }
    },
    {
      "disposition": "resolved",
      "disposition_detail": null,
      "evidence": { "log": null, "result": null },
      "item": { "input": "a.json", "scenario_id": "alpha" },
      "key": "alpha",
      "resolution": {
        "log": "file-content:b3:296091c52ac7c4c7ae61bd9fba4d1077e3221ebf213b4d97c91fb63bdb50d4eb",
        "result": "collection-value:b3:2d3e0258b960288a3b6fb835d417345c38ca86dd2b8e71caca43f862f949bd22"
      }
    },
    {
      "disposition": "skipped",
      "disposition_detail": {
        "code": "upstream_not_activated",
        "terminal_evidence": null
      },
      "evidence": { "log": null, "result": null },
      "item": { "input": "c.json", "scenario_id": "gamma" },
      "key": "gamma",
      "resolution": { "log": null, "result": null }
    }
  ],
  "schema": 1
}
```

The member array is ordered by whole-member canonical bytes, so the encoded
order is `beta`, `alpha`, `gamma` — `"execution_failed"` sorts before
`"resolved"` sorts before `"skipped"` at the first differing byte. The order is
deliberately not the key order, which demonstrates that array position carries
no addressing meaning.

The canonical bytes — 954 bytes, one line, no whitespace, no trailing newline —
are exactly:

```text
{"member":[{"disposition":"execution_failed","disposition_detail":{"code":"nonzero_exit","terminal_evidence":{"exit_code":2}},"evidence":{"log":"file-content:b3:40cd7d7369b3051d5699ec9e2cfdf28bb145cdd0a616e392aad9e0731120df18","result":null},"item":{"input":"b.json","scenario_id":"beta"},"key":"beta","resolution":{"log":null,"result":null}},{"disposition":"resolved","disposition_detail":null,"evidence":{"log":null,"result":null},"item":{"input":"a.json","scenario_id":"alpha"},"key":"alpha","resolution":{"log":"file-content:b3:296091c52ac7c4c7ae61bd9fba4d1077e3221ebf213b4d97c91fb63bdb50d4eb","result":"collection-value:b3:2d3e0258b960288a3b6fb835d417345c38ca86dd2b8e71caca43f862f949bd22"}},{"disposition":"skipped","disposition_detail":{"code":"upstream_not_activated","terminal_evidence":null},"evidence":{"log":null,"result":null},"item":{"input":"c.json","scenario_id":"gamma"},"key":"gamma","resolution":{"log":null,"result":null}}],"schema":1}
```

Digesting those bytes under `giwri:v1:gather-population` gives:

```text
gather-population:b3:13d5c36b46287ae741557dcdc1299af8d4638846e27aad561cd432c9f010da8c
```

The zero-cardinality population is the second fixture. Its canonical bytes are
24 bytes:

```text
{"member":[],"schema":1}
```

```text
gather-population:b3:fc8cf510146cc92def48a54fcdf7dfbb2314c235e7a299d06e81610a8b1dd849
```

Both digests were computed with an independent BLAKE3 implementation validated
against the published BLAKE3 hash, keyed-hash, and derive-key test vectors, so
they are a genuine cross-check of the engine encoder rather than a restatement
of it. The implementation must reproduce both exactly.

## Conformance obligations this freeze adds

Freezing this encoding adds four fixtures to the mapped-expansion/gather
conformance set already required by
[`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md):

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
   `WakingResult` because neither exists for this pre-Waking terminal state.

The boundary-Summon architecture adds a fifth guard **without changing the v1
fixture bytes**:

5. schema 1 rejects `publish_ambiguous`; a test that later permits Publish as an
   expansion template must first select a deliberately versioned population
   layout capable of encoding it rather than modifying this encoder in place.

## What this freeze does not decide

This document fixes bytes. It decides none of the following, and none of these
concerns should be read into the encoding:

- **No join or acceptance policy.** Whether a population is acceptable — all
  resolved, a threshold, top-k, a quality gate — is ordinary downstream Summon
  computation. Gather remains a projection declaration with no acceptance
  semantics, no winner selection, and no control-flow role.
- **No CAS-facing query API.** Reverse lookup from a population digest to the
  manifests that observed it is a derived index whose shape and interface are
  out of scope. Nothing here grants workflow code the ability to address a
  population by digest.
- **No fault-engine semantics.** Fault overlays, injection points, and
  conformance for them are governed by
  [`fault-injection-semantics-and-conformance.md`](fault-injection-semantics-and-conformance.md)
  and are untouched.
- **No projection record shapes.** The default projection (resolved member
  values plus declared mapped keys) and richer projections are their own
  canonical values under their own digest domains. Their layouts remain open
  and are a separate freeze.
- **No provenance manifest layout.** The manifest's fields, its association
  record, and the reverse index remain open.
- **No physical storage decisions.** Table decomposition, residency, and
  archive behaviour are governed by requirements 5 and 14 and by
  [`retention-residency-and-archive-semantics.md`](retention-residency-and-archive-semantics.md).
- **No authored Gather surface change.** The Gather surface —
  `expansion`, `member-slot`, and a single `slots.population` collection output
  — is unchanged. Richer projection syntax remains a future `giwri_schema`
  version.
- **No decision that boundary Summons are legal expansion templates.** That is
  intentionally deferred because allowing a Publish template would require
  every terminal Publish outcome, including `publish_ambiguous`, to be
  representable by the population encoding.

## Settled decisions (formerly "Open before freeze")

All items have been settled by project review. The original numbering is
preserved as **S1**–**S8** so earlier references stay traceable.

- **S1. The `disposition_detail` code registry — settled 2026-08-25.** The V1
  registry is frozen as the closed table in
  [`disposition_detail`](#disposition_detail), which is the recommended small
  registry plus the dedicated top-level `input_conflicted` disposition/detail
  for the pre-Waking conflicting-input-binding case. The `input_conflicted` evidence shape lists
  every conflicting binding (source and target), settled the same date.
- **S2. Which crate owns the encoder — settled 2026-08-25, revised
  2026-09-17.** The workspace records to exactly one JCS encoder, and the
  population encoder lives in its own dedicated crate. As settled, that
  encoder was `CanonicalJson` in `giwri-definition` and the population crate
  depended on `giwri-domain` and `giwri-definition` both. `giwri-definition`
  has since been dissolved into `giwri-grammar` and `giwri-ritual` with the
  encoder moved down, so `CanonicalJson` is `giwri-domain`'s and the
  population crate depends on `giwri-domain` alone — narrower coupling than
  the decision asked for, not wider. See
  [Encoding contract inherited from requirement 6](#encoding-contract-inherited-from-requirement-6).
- **S3. Non-duplication between `resolution` and `evidence` — settled
  2026-08-25.** `resolution` and `evidence` are a partition of per-slot values
  by outcome status; a slot is never non-`null` in both. This follows from the
  settled definition of candidate evidence as retained candidates that did
  *not* become authoritative outputs, reinforced by the settled non-duplication
  rule between candidate evidence and terminal detail. See
  [`resolution` and `evidence`](#resolution-and-evidence).
- **S4. Member array sort rule — settled 2026-08-25.** Whole-member canonical
  bytes, one rule for keyed and unkeyed populations alike. Array order carries
  no meaning, so legibility does not justify a discriminated second rule, and
  the single rule is the existing `canonical_set` code path minus
  deduplication.
- **S5. Derivable aggregates — settled 2026-08-25.** None are serialized.
  Cardinality is the length of `member`; disposition counts are obtained by
  counting. Counts belong to projections, not to population content.
- **S6. Mapped key value type — settled 2026-08-25.** The item member named by
  `key` must hold a JSON string, validated at membership record. Admitting
  numbers would require a canonical number-to-string coercion rule and
  reintroduce the number-formatting question into identity.
- **S7. Ordinal exclusion and order-sensitive workflows — settled
  2026-08-25.** Ordinal is excluded entirely. Order-sensitive workflows carry
  the index inside the mapped item — "collection order is semantic" is
  something an author states in the data, not something the engine infers. An
  always-present ordinal would make every input-collection reorder produce a
  different population identity, violating convergence. The alternative of a
  declared per-expansion-site opt-in is deferred to `DEFERRED.md` for when a
  concrete use case arises.
- **S8. `schema` constant location — settled 2026-08-25.** A
  population-record-family constant at `1`, following `TREE_RECORD_SCHEMA`
  rather than sharing `CANONICAL_RECORD_SCHEMA`. Record families must be able
  to move layout versions independently.

## Schema 2: consumer-admission migration in progress

The accepted freeze above describes **schema 1 only**. Its bytes, six-member
vocabulary, sort rule, and `giwri:v1:gather-population` derivation context remain
unchanged and must remain readable. The owner-authorized consumer-admission
plan (revision 8.7, §§4.7–4.9, 5.5; phase 2.3) requires an independently
versioned schema 2. This section normatively specifies the schema-2 bytes and
provenance boundary; it does not claim that a schema-2 encoder, verifier,
digest-domain wiring, or runtime execution path exists.

### Root and member layout

Schema 2 has a root object with exactly three always-present members:

| Member | Type | Meaning |
| --- | --- | --- |
| `cohort` | object or `null` | Gather gate result; `null` when no count outcomes were authored |
| `member` | array | exhaustive authoritative membership, including `[]` |
| `schema` | integer `2` | record-layout version |

JCS orders these members `cohort`, `member`, `schema`. When present, `cohort`
has exactly `disposition`, `disposition_detail`, `n`, and `outcome`. `n` is the
exact member count. A matched declared cohort outcome has `disposition:
"resolved"`, `disposition_detail: null`, and `outcome` equal to its declared
outcome name. An unmatched cohort has `disposition: "contract_failed"`, the
registered `gather_outcome_unmatched` detail with `terminal_evidence: null`,
and `outcome: null`. A no-outcomes Gather has `cohort: null`, but still
materializes its population. The cohort object's JCS order is `disposition`,
`disposition_detail`, `n`, `outcome`.

Every schema-2 member has exactly these eight members, always present:

| Member | Type | Meaning |
| --- | --- | --- |
| `disposition` | string | terminal class, schema-2 vocabulary |
| `disposition_detail` | object or `null` | registered typed terminal detail |
| `evidence` | object | retained candidate value per declared template slot |
| `item` | any canonical JSON value | mapped semantic collection element |
| `key` | string or `null` | mapped key, or `null` when none was declared |
| `outcome` | string or `null` | declared gate outcome when resolved as a gate; otherwise `null` |
| `resolution` | object | authoritative value per declared template slot |
| `selected` | canonical semantic value reference or `null` | the Gather `member-slot` value when present in `resolution` |

`selected` uses the schema-1 semantic value reference representation, not an
inlined payload: a non-null value is the canonical `ContentDigest` string
allowed by the selected slot's declared kind, and the reference must equal the
corresponding `resolution` entry. This keeps the slot-kind/domain validation in
[How values are referenced](#how-values-are-referenced) applicable unchanged.

Member JCS order is `disposition`, `disposition_detail`, `evidence`, `item`,
`key`, `outcome`, `resolution`, `selected`. `selected` is `null` when the
member did not resolve the declared slot; it is never sourced from retained
candidate `evidence`. With no declared template slots, `resolution` and
`evidence` are `{}`; otherwise both are exhaustive over the pinned template
slot set with explicit `null` values, as schema 1 specifies. Schema 2 sorts
complete member encodings by canonical JSON bytes ascending, retaining
duplicates. No ordinal or source collection position is added.

The schema-2 terminal vocabulary is the schema-1 set plus `cancelled`; schema 1
itself remains unchanged. `pending` remains invalid. Schema 2 reuses schema-1
detail shapes for existing codes and registers the plan's added codes plus the
already registered `unclaimed_exit` code (decision log §16; `terminal.rs`).
Their schema-2 semantic detail shapes are:

| Disposition | Code | `terminal_evidence` |
| --- | --- | --- |
| `execution_failed` | `unclaimed_exit` | `{"exit_code": <integer>}` (including `0`) |
| `contract_failed` | `outcome_unmatched` | `null` |
| `contract_failed` | `group_outcome_unmatched` | `null` |
| `contract_failed` | `gather_outcome_unmatched` | `null` |
| `cancelled` | `group_stop` | `{"group": <authored group name>, "started": <boolean>}` |

For schema-2 `cancelled`, the `group_stop` detail envelope is exactly an object
with `code` equal to `group_stop` and `terminal_evidence` equal to the table's
typed object. JCS orders that evidence `group`, `started`. The `started`
boolean is copied from the finalized cancellation classification; it is not
defined as a claim that a Waking record exists. For an observed
pre-Waking cancellation it is `false`. For a member that started and was
stopped it is `true`. Under §4.8 recovery, a launched member after `GroupStop`
with unknown outcome is also recorded as `started: true`, even when its Waking
was never recorded: this is the prescribed fenced-launch classification, not
evidence of an observed Waking. The execution-specific stop key is not repeated
in semantic bytes.

### Cohort evaluation, identity, and verification

The plan's count-outcome rules (§4.7) apply to complete results using exact
rational comparisons against full membership. The cohort result body is exactly
`{outcome, n}` as specified in §4.7, with `disposition` and
`disposition_detail` wrapping its terminal status. It is order-free. An `empty`
outcome, if declared, takes precedence at `n = 0`; otherwise the plan's count
precedence applies. A Gather used as a fail-fast group member
cannot declare count outcomes. A group stop never authorizes cancelled
member partial artifacts to enter the CAS.

The `group_stop` projection deliberately includes the authored group name and
member `started` flag in semantic content. They identify the authored cancellation group and the recorded cancellation
classification, including the fenced-launch unknown-outcome case prescribed by
§4.8. They do not assert that a Waking was observed. The complete stop key
`(scope continuation, group, group occurrence)` and owning continuation remain
exclusively in the authoritative GroupStop/terminal records referenced by the
provenance manifest. Those runtime identities can differ across observations
of otherwise equal semantic member facts and therefore must not enter the
population digest. The population commits to the semantic cancellation
classification; the manifest plus authoritative record closure proves which
exact stop record caused it.

Verification starts from the manifest and referenced authoritative closure.
It checks every occurrence has exactly one final record and that each
`cancelled` record's GroupStop key resolves in the same owning lineage; derives
`group` and `started` for its semantic detail; checks declared outcomes and the
selected slot against each final resolution; recomputes the cohort result from
the complete member-result multiset; sorts full member encodings; JCS-encodes
and compares byte-for-byte with the stored schema-2 record. No caller-supplied
or partial population is authoritative. The association is recorded atomically
only after reconstruction succeeds and referenced content is durable.

Schema 2 uses `DigestDomain::GatherPopulationV2` with the distinct context
`giwri:v2:gather-population` and domain token `gather-population-v2`; its
record-family schema constant is independently set to `2`. The schema-1
encoder and verifier remain available under `DigestDomain::GatherPopulation`,
context `giwri:v1:gather-population`, and domain token `gather-population`; no
schema-1 byte or detail shape changes. This is an encoding specification, not a claim that its encoder,
verifier, digest-domain wiring, or runtime execution path has been implemented.
