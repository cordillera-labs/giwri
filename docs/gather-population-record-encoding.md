# Gather population record encoding

> **ACCEPTED FREEZE — schema 2, accepted 2026-12-28.**
> This document defines the exact canonical `GatherPopulation` record encoding.
> It is normative. Changing any frozen decision requires a new digest derivation
> context, never a silent reuse of `giwri:v2:gather-population`.

The semantics this encoding serves are settled elsewhere: the ontology in
[`gather-projection-and-materialization-semantics.md`](gather-projection-and-materialization-semantics.md),
the runtime contract in
[`mapped-expansion-runtime-semantics.md`](mapped-expansion-runtime-semantics.md),
and the persistence obligations in
[`persistence-schema-freeze-requirements.md`](persistence-schema-freeze-requirements.md)
§6 and §15. This document fixes bytes, precisely enough that two independent
implementations produce byte-identical records and therefore one identity.

## Schema 1 is retired

**[Settled 2026-12-28, owner decision]** Schema 1 was frozen on 2026-08-25 and
never implemented: no encoder existed and no population was ever written under
it. It is retired rather than built. Its derivation context
`giwri:v1:gather-population` is **burned**: no build may write or read a record
under it, and it is never reused. This supersedes the 2026-11-28 instruction to
drop `input_conflicted` and `skipped` when the schema-1 encoder was built, since
there is no schema-1 encoder. The schema-1 text is in this file's history.

Schema 2 differs from schema 1 in these ways:

- the root gains `outcomes`, the Gather's cohort result;
- every member gains `outcomes`, its own outcome labels;
- `cancelled` joins the vocabulary, with its `group_stop` detail;
- `input_conflicted` and `skipped`, which no runtime can produce, are gone;
- `json` slot values are admitted, under the `json-value` domain.

## Marking convention

**[Derived]** marks a decision that follows from a settled document or from the
implemented encoder conventions. **[Settled]** marks a decision made by this
freeze, with its date. A 2026-08-25 marker is a schema-1 decision schema 2
carries over unchanged. A settled decision changes only the way any other frozen
decision changes.

## Encoding contract inherited from requirement 6

**[Derived]** A `GatherPopulation` is a structured canonical semantic value. It
encodes as RFC 8785 canonical JSON (JCS) and is digested with BLAKE3 in
key-derivation mode under the `gather-population` domain.

**[Settled 2026-08-25]** The workspace has exactly one JCS encoder, ever:
`CanonicalJson` in `giwri-domain`. No crate may introduce a second RFC 8785
implementation for any record family.

**[Settled 2026-12-28]** The population codec is a module of `giwri-engine`,
`gather_population`. Schema 1 planned a dedicated crate. That would now
duplicate the engine's one codec for `disposition_detail`, which this record
must carry in exactly the form a `WakingResult` records it.

Consequences not restated individually:

- object members are ordered by member name compared as UTF-16 code units;
- strings use RFC 8785 minimal escaping, and numbers its number-to-string
  algorithm;
- duplicate member names are impossible;
- there is no insignificant whitespace anywhere in the encoded bytes.

## The record

### Root object

**[Settled 2026-12-28]** The root object has exactly three members, always
present.

| Member | Type | Meaning |
| --- | --- | --- |
| `member` | array of member objects | the exhaustive authoritative membership |
| `outcomes` | array of strings | the Gather's cohort outcomes that hold |
| `schema` | integer | the record layout version, `2` |

`outcomes` holds sorted, distinct names, as in `GroupResult`. It is `[]` both
when the Gather declares no outcomes and when it declares some and none holds:
the pinned definition says which, and no consumer can observe a difference.

**[Settled 2026-08-25]** `schema` is a population-record-family constant, not
one shared with another record family. `member` is always present, including for
a zero-cardinality population. No derivable aggregate is serialized:
cardinality is the length of `member`, and disposition counts are obtained by
counting. `outcomes` is not such an aggregate, because the authored thresholds
that decide it are not in the record.

### Member object

**[Settled 2026-12-28]** Every authoritative member appears exactly once, and
every member object carries **all seven** members below, with an explicit `null`
where a value does not exist. Nothing is elided.

| Member | Type | Meaning |
| --- | --- | --- |
| `disposition` | string | terminal disposition class, closed vocabulary |
| `disposition_detail` | object or `null` | registered typed terminal detail |
| `evidence` | object | retained candidate value per declared template slot |
| `item` | any canonical JSON value | the mapped semantic collection element |
| `key` | string | the declared mapped key |
| `outcomes` | array of strings or `null` | the member's own outcome labels |
| `resolution` | object | `ActivationResolution` value per declared template slot |

#### `key`

**[Settled 2026-08-25]** The JSON string found at the item member named by the
expansion site's `key`, carried verbatim. Keys are unique within a membership.
An element without such a string, or a repeated key, fails the site before any
member exists, so it never reaches this record. **[Settled 2026-12-28]** The
authored surface requires `key`, so it is never `null`.

#### `item`

**[Settled 2026-08-25]** The element is inlined as its canonical JSON value, not
referenced by digest: no digest domain identifies one element of a collection.

#### `disposition`

**[Settled 2026-12-28]** Exactly one of:

```text
resolved
execution_failed
contract_failed
abandoned
cancelled
```

`publish_ambiguous` and `publish_conflict` are not legal. A boundary Publish
Summon may not be an expansion template
([`boundary-summon-expansion-template-decision.md`](boundary-summon-expansion-template-decision.md)),
and permitting one requires a new layout. `pending` is the absence of a
disposition and cannot appear. The time a disposition was observed stays in
provenance.

#### `disposition_detail`

**[Derived]** `null` when `disposition` is `resolved`, otherwise an object of
exactly two members:

| Member | Type | Meaning |
| --- | --- | --- |
| `code` | string | the registered detail code |
| `terminal_evidence` | object or `null` | the code's typed evidence, `null` when it carries none |

**[Settled 2026-12-28]** The registry is the engine's `DetailCode` registry, not
a second table: each code belongs to one disposition and has one evidence shape.
A code is legal here when its disposition is, and when an ordinary Activation can
end with it; the codes only an expansion site can end with are refused. Adding a
detail code is not a layout change. Changing a registered code's evidence shape
is.

**[Settled 2026-12-28]** A `cancelled` member's code is `group_stop`, and its
evidence is `{"started": <boolean>}`: whether the member had begun a Waking when
its group stopped. The authored group name is **not** included. It is source
linkage, like the expansion-site name, and would keep equal populations from two
groups from converging.

**[Derived]** `terminal_evidence` must not restate a declared-slot candidate
value that already appears in `evidence`.

#### `outcomes`

**[Settled 2026-12-28]** For a `resolved` member, the sorted distinct outcome
labels its Activation carries, `[]` when there are none. `null` for every other
disposition, which has no labels.

#### `resolution` and `evidence`

**[Derived]** Both are objects keyed by declared template slot name, and both
are **exhaustive** over the slots the pinned template declares. A slot with no
value is `null`, never an omitted key. A template with no slots yields `{}`.

- `resolution` carries the member's authoritative value for that slot.
- `evidence` carries a retained candidate value that did **not** become
  authoritative.

**[Settled 2026-08-25]** A slot is never non-`null` in both. A `resolved` member
has `null` at every `evidence` slot, and every other member has `null` at every
`resolution` slot.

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

The array order is legible to no one and carries no meaning.

**[Settled 2026-08-25]** Array order is a canonicalization discipline and is
**not** semantic. No ordinal, scheduler order, or source collection index appears in
the record, so a downstream consumer cannot recover source order from the
population and must not attempt to infer it from array position. A workflow for
which collection order is genuinely semantic represents that order **inside the
mapped item** — an item member carrying its own index — which is authorable
today and makes the ordering fact explicit, projectable, and correctly
reuse-affecting.

## How values are referenced

**[Derived]** Immutable values are referenced by `ContentDigest`, rendered
`<domain>:<algorithm>:<hex>`. The legal domain follows the slot's declared kind:

| Declared slot kind | Legal digest domain |
| --- | --- |
| `file` | `file-content` |
| `tree` | `tree` |
| `collection` | `collection-value` |
| `json` | `json-value` |

**[Settled 2026-08-25]** A value whose domain does not match its slot's declared
kind is a malformed record. Encoders refuse it and readers reject it.

**[Derived]** A digest here is engine-side durable history. It is not delivered
to a consumer: the workflow-facing form is the directory
[`mapped-expansion-runtime-semantics.md`](mapped-expansion-runtime-semantics.md)
defines, which names no digest. Retention and residency administration never
rewrite these references.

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
`giwri:v2:gather-population`, over the exact JCS bytes of the root object with
no trailing newline and no framing.

**[Derived]** Equal canonical content converges to one identity, including
across expansion sites and visits. A digest collision between different canonical
values is an integrity failure.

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

**[Derived]** Changing any decision here changes the canonical encoding and
requires a **new digest derivation context**.

**[Settled 2026-12-28]** Schema 2 keeps the domain token `gather-population`.
Schema 1 had required a second token for a second layout, so that stored v1
digest strings would stay parseable. None was ever stored, so there is nothing
to keep apart. A **later** layout, which will follow records that do exist, takes
its own context *and* its own domain token, and the schema-2 codec is then
retained unedited.

**[Settled 2026-08-25]** A reader refuses a `schema` value it does not implement
and an unknown member. No record is rewritten and no digest is migrated. Adding
or removing a member, changing the member order rule, changing a slot map's
exhaustiveness, adding a disposition class, and changing the digest rendering
are all layout changes.

## Worked example

A three-member population from a site declaring `key = "scenario_id"`, whose
template declares the slots `log` (`file`) and `result` (`json`), under a
fail-fast group. One member resolved with the label `pass`, one failed with a
retained log, and one was cancelled before it started. The Gather declares no
outcomes.

The digests are the real identities of `alpha log\n` and `beta failed\n` as
file content, and of `{"score":3}` as a JSON value. The canonical bytes (1017 of
them, one line, no trailing newline) are exactly:

```text
{"member":[{"disposition":"cancelled","disposition_detail":{"code":"group_stop","terminal_evidence":{"started":false}},"evidence":{"log":null,"result":null},"item":{"input":"c.json","scenario_id":"gamma"},"key":"gamma","outcomes":null,"resolution":{"log":null,"result":null}},{"disposition":"execution_failed","disposition_detail":{"code":"nonzero_exit","terminal_evidence":{"exit_code":2}},"evidence":{"log":"file-content:b3:fc6b091882f8efdfb1690ca05efeb57a15865e15aada58ad6923fdc8d8bb748d","result":null},"item":{"input":"b.json","scenario_id":"beta"},"key":"beta","outcomes":null,"resolution":{"log":null,"result":null}},{"disposition":"resolved","disposition_detail":null,"evidence":{"log":null,"result":null},"item":{"input":"a.json","scenario_id":"alpha"},"key":"alpha","outcomes":["pass"],"resolution":{"log":"file-content:b3:08256c83190c091c11986bc1bfb86f5f984a32e1ecde1863364549a732e1ad01","result":"json-value:b3:d1efd668b9dce64b9f5d3c327fc7cccbb9e8a25d6b1c31f19bb6a3fbd13798f5"}}],"outcomes":[],"schema":2}
```

```text
gather-population:b3:cfbc387b8a7993a96b26bb12093d8268c4a71a6f430b7f0e1c176a3b31996665
```

The encoded order is `gamma`, `beta`, `alpha`, because whole-member bytes start
with the disposition. Array position carries no meaning.

The second fixture is an empty population whose Gather declares the outcome
`none` over a vacuous criterion. Its canonical bytes are 44 bytes:

```text
{"member":[],"outcomes":["none"],"schema":2}
```

```text
gather-population:b3:f6c6e517acdeb6b3b444baf3260f60fd9d010379a96d975434df37748ca5f211
```

All of these digests were computed with the reference BLAKE3 implementation's
own bindings, outside this workspace. The implementation must reproduce them
exactly.

## Conformance obligations

1. Both worked examples reproduce byte-for-byte and digest-for-digest.
2. Two populations differing only in observation facts (timestamps, runtime
   UUIDs, executor identity, source site) or in member construction order produce
   identical bytes.
3. The population is reproduced byte-identically from its `GatherResolution`
   plus the authoritative record closure that names.
4. The codec refuses `publish_ambiguous`, `publish_conflict`, `skipped`, and
   `input_conflicted`; a detail whose code belongs to another disposition; a
   value in the wrong slot map or domain; and members out of canonical order.
5. The codec refuses `schema: 1`.

## What this freeze does not decide

- **No acceptance judgment beyond declared count outcomes.** Top-k, winner
  selection, and richer quality gates are ordinary downstream computation.
- **No reverse index** from a population digest to the observations of it.
- **No authored Gather surface.** That is `expansion`, `member-slot`, and
  optional `outcomes`; the single `population` output is not declared.
- **No order-sensitive population.** A declared per-site opt-in stays in
  `DEFERRED.md`; an author who needs order carries an index inside the item.
- **No physical storage decision.**
