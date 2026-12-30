# Mapped expansion runtime semantics

**Status:** Accepted 2026-12-28.

This document fixes how the runtime executes an Expansion and its Gather: what
is recorded and when, how an expansion site can fail, what a Gather's consumer
reads, and what a resumed run may trust. The authored surface is in
[`authored-surface-schema.md`](authored-surface-schema.md), the ontology in
[`gather-projection-and-materialization-semantics.md`](gather-projection-and-materialization-semantics.md),
and the canonical population bytes in
[`gather-population-record-encoding.md`](gather-population-record-encoding.md).
It honours §4.8 and §4.9 of the
[consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md).

## The order of facts

```text
collection producer resolves
        |
the site reads the preserved collection and decides its membership
        |
one transaction: ExpansionInstance + every MappedOccurrence   (or a failure)
        |
one admission per occurrence, each an ordinary Activation of the template
        |
every member settles
        |
one transaction: GatherResolution naming the GatherPopulation and its delivery
        |
consumers of the Gather admit
```

1. **Membership before members.** No mapped Activation is admitted until the
   `ExpansionInstance` and all of its occurrences are durable. The membership
   never changes afterwards. A resumed run reads it back and never reads the
   collection again to rebuild it, nor reruns the collection's producer.
2. **A site is not an Activation.** It runs no payload, has no Waking, retry, or
   reuse decision, and consumes no Activation budget. Its members do.
3. **Members are ordinary Activations.** Each has its own admission decision,
   resolved inputs, reuse decision, retries, and disposition. They are unordered
   siblings, and any concurrency limit applies to them as to any other
   Activation.
4. **Zero members is a complete population.** The site resolves, and its Gather
   settles at once.
5. **Every visit expands again.** Inside a loop each visit has its own instance,
   occurrences, member Activations, and Gather resolution, even when the
   collection value is the same.

## Deciding the membership

The site reads its `collection` slot's value: a JSON array. In this order:

1. more than 1,000 elements fails with `population_limit_exceeded`;
2. elements are then read in source order. The first that is not an object with
   a JSON string at the site's `key` fails with `mapped_key_invalid`, and the
   first whose key an earlier element already used fails with
   `mapped_key_duplicate`.

The first failure found is the one recorded. Any JSON string is a legal key,
including the empty one: a key is never used as a path.

Equal elements under different keys are different members. Reordering the
collection gives each occurrence another ordinal but the same key and item, and
therefore the same canonical population.

## A site can fail

A bad collection is a fact about data a producer wrote, so it is a result the
Ritual can handle rather than an engine error.

- The site's disposition is `resolved` or `contract_failed`. The failure's
  detail code is one of the three above, with this evidence:

  | Code | `terminal_evidence` |
  | --- | --- |
  | `population_limit_exceeded` | `{"members": <count>}` |
  | `mapped_key_invalid` | `{"element": <zero-based index>}` |
  | `mapped_key_duplicate` | `{"element": <zero-based index of the repeat>}` |

- A failed site has **no** occurrences, so its members, its Gather, and a group
  over it never exist for that visit. Consumers of those are not admitted.
- A handler tests the site like any producer:

  ```toml
  when = { producer = "reviews", disposition = "contract_failed" }
  ```

  including by `detail`, and may read `<site>.disposition`, the JSON object
  `{ detail, disposition, n, schema }`. `n` is the membership size and `null`
  when the site failed; `detail` is `null` when it resolved.
- `giwri check` reports a site failure nothing handles, exactly as it reports a
  Summon's. A run in which one occurs unhandled does not succeed.

Validation proves admission over both results. A consumer that needs the
population cannot be admitted beside a failed site, and a handler of the failure
cannot be admitted beside a resolved one.

## Records

Both existing reserved families are used, and one is new. All are ordinary
UUIDv7-identified observations owned by the writing continuation.

**`ExpansionInstance`** (schema 1). Its key is the scope continuation, the
authored site name, the visit path, and the anchor: the fact that settled the
collection. A second instance for one key in one lineage is an integrity
failure. It records the collection's digest and the fact that supplied it, and
its result: either the ordered list of occurrences or a failure detail.

**`MappedOccurrence`** (schema 1). Its key is its instance and its ordinal. It
also records the mapped key. The item itself is not copied: it is the element at
that ordinal of the instance's preserved collection. A mapped Activation's
admission is anchored on its occurrence, which is what gives two members of one
site distinct identities.

**`GatherResolution`** (schema 1, new family). Its key is the scope
continuation, the Gather name, the visit path, and the instance. It records the
`GatherPopulation` digest, the delivered value's digest, the cohort `outcomes`,
and for every occurrence the Activation and terminal fact it was read from. It
is therefore both the fact consumers anchor on and the population's provenance
manifest. The reference is one-way: the population does not name it.

An unregistered family was needed because no existing one can carry this: a
Gather is not an Activation, and `GroupResult` counts votes without keeping
values.

## What a Gather's consumer reads

**[Settled 2026-12-28, owner decision]** `<gather>.population`, bound to a view
`target`, is a directory:

```text
<target>/
  index.json
  0001/value
  0002/value
  0003/
```

There is one numbered folder per member and an index. `value` is the member's
`member-slot` value in its own kind: a file, a JSON file, a collection file, or
a directory for a `tree` slot. A member with no such value, because it failed or
was cancelled, still has its folder, and the folder is empty.

`index.json` is canonical JSON:

```json
{
  "members": [
    {
      "detail": null,
      "disposition": "resolved",
      "folder": "0001",
      "key": "alpha",
      "outcomes": ["pass"],
      "value": "0001/value"
    }
  ],
  "n": 1,
  "outcomes": [],
  "schema": 1
}
```

- Members are ordered by `key`, compared as UTF-8 bytes, and folders number that
  order from `0001`. Source and completion order are not visible.
- `detail` is the population's `disposition_detail`. `value` is `null` when
  there is none, and `outcomes` is `null` unless the member resolved.
- The top-level `outcomes` is the Gather's cohort result.
- No digest, UUID, path outside the directory, or timestamp appears.

The directory is an ordinary immutable `tree` value, computed from the
population and the Gather's `member-slot` alone. A consumer's reuse identity
covers exactly that tree, so it changes when any fact in the index changes. This
replaces the earlier "minimal" default projection of values and keys: a
`contract_failed` member would otherwise vanish from its reader's view.

A population is its own value and not a `collection`, and a Gather does not
declare it. It can be bound only to a view target. As an `env` value, `stdin`,
another Expansion's collection, a field path, a Publish source, or a loop
`state` source it is refused.

`<gather>.disposition` is unchanged: `{ n, outcomes, schema }`.

## Groups over an expansion

A group may have one expansion as its only member. Its votes are the members'
results, n is the recorded population size, and a population of zero settles it
at once. A fail-fast group over an expansion stops exactly as a static one does:
its stop is anchored on the `ExpansionInstance`, and running members are
cancelled. The Gather over that expansion still settles, with `cancelled`
members.

## Inspection

- `giwri report` prints a site and its members as one entry, folding members
  that ended alike, and its JSON names each member visit's key in `member`.
- The run overlay (schema 2) lists each branch's `expansions`, names a member
  Activation's key and occurrence in `member`, and lists Gathers among its
  cohorts.
- `giwri why activation --trace` walks from a Gather to its members, from a
  member's item to its expansion, and from there to the collection. `why fact`
  accepts an `ExpansionInstance` and a `GatherResolution`, `why group-result` a
  `GatherResolution`, and `why summon` a site.

## Resume and reuse

- A resumed run recovers the membership, and each occurrence is unadmitted,
  unsettled, or settled independently. Settled members are not run again.
- A crash before the membership transaction leaves no instance; the resumed run
  decides it from the same preserved collection. A crash after it leaves all of
  it.
- Two sibling resumes of one unexpanded run may each record an instance. They
  are concurrent observations and both survive; each lineage reads its own.
- Members reuse prior results individually. A member's reuse identity contains
  its item and other inputs, not its ordinal, key, or population.

## Cost

A population of 1,000 trivial shell members, with no sandbox and a release
build on 4 cores, ran in 12 s eight at a time and in 16 to 26 s one at a time
(2026-12-28). `report`, `graph`, and `why --trace` over it each answered within
one second. This is a measurement, not a gate.

## Not in this version

- **Nested expansion.** The collection of one site may not come from another
  site's template. Validation refuses it.
- **Shared templates.** One template serves one site. Validation refuses more.
- **Order-sensitive populations** and projections other than `member-slot`.
