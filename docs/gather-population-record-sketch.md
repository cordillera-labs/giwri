# Gather population record sketch

> **NON-NORMATIVE DRAFT. Nothing here is frozen.**
> This sketch drafts the canonical runtime `GatherPopulation` record so its encoding
> decisions surface early. It freezes at **Milestone 4**, or earlier if Milestone 2/3
> reuse-envelope work needs the projection identity first. Every field or rule marked
> **OPEN** is a named hole, not a decision. The closing checklist enumerates them all.

The settled ontology is in `gather-projection-and-materialization-semantics.md`; the
control commitments are in `control-execution-semantics.md`; the persistence obligations
are `persistence-schema-freeze-requirements.md` §6 and §15. This document adds no
semantics — it proposes bytes for semantics already settled elsewhere.

## Anchor 1: authored omission and semantic canonicalization are different questions

> **Authored-document records preserve omission. Canonical engine-semantic records have one canonical representation for each resolved semantic value.**

A normalized *document* record identifies the authoring. An author writing out an
explicit default is a real revision difference, so `document_normalization.rs` leaves an
omitted field absent and does not fill defaults.

A canonical *engine semantic* record instead resolves every semantic choice before it is
hashed. Semantically meaningful unavailability must therefore have one explicit canonical
representation. For the population member envelope, that means every authoritative member
is present and every declared resolution/evidence slot is present with either its value or
JSON `null`.

This does **not** mean every canonical record must literally serialize every derivable or
empty field. A schema may canonically omit an empty collection or derive a redundant
aggregate if that omission itself is the one defined representation. The requirement is
that semantically equivalent resolved values cannot acquire different content identities
because one producer happened to spell an implicit choice differently.

## Anchor 2: the V1 population's identity is the total enumeration, nulls included

> **Every authoritative member appears exactly once. A resolution or evidence entry that did not participate is an explicit JSON `null`, never an omitted key.**

Projection and narrowing decide only which data receives named handles for further
processing in the Ritual. They never change the canonical population content ID. A
zero-cardinality expansion is a valid complete population and produces a valid population
record with an empty member list.

## Record sketch, version 1

Canonical encoding follows the settled contract: RFC 8785 (JCS) bytes, BLAKE3 under a
per-domain context of the form `giwri:v1:<kebab>`, and the record-encoding marker
`"schema": 1` inside the digested bytes so the layout version travels with the content.

The sketch intentionally contains **no expansion-site or runtime-instance identity**. The
semantic population is proposed as a pure content value; the provenance manifest says
which `ExpansionInstance` at which authored site produced/observed that value.

```json
{
  "schema": 1,
  "cardinality": 3,
  "member": [
    {
      "key": "alpha",
      "ordinal": 0,
      "item": { "scenario_id": "alpha", "input": "a.json" },
      "disposition": "resolved",
      "resolution": { "log": null, "result": "file-content:blake3:1f0a…" },
      "evidence": { "log": null, "result": null },
      "disposition_detail": null
    },
    {
      "key": "beta",
      "ordinal": 1,
      "item": { "scenario_id": "beta", "input": "b.json" },
      "disposition": "execution_failed",
      "resolution": { "log": null, "result": null },
      "evidence": { "log": "tree:blake3:9c31…", "result": null },
      "disposition_detail": { "code": "nonzero_exit" }
    },
    {
      "key": "gamma",
      "ordinal": 2,
      "item": { "scenario_id": "gamma", "input": "c.json" },
      "disposition": "skipped",
      "resolution": { "log": null, "result": null },
      "evidence": { "log": null, "result": null },
      "disposition_detail": { "code": "upstream_not_activated" }
    }
  ]
}
```

Field by field:

- **`schema`** — the record-encoding marker, per the existing convention. Not the
  authored surface version.
- **`cardinality`** — exact authoritative membership count. **OPEN:** whether this and
  other derivable aggregates are serialized or derived; canonical semantic totality does
  not by itself require redundant fields to be stored.
- **`member`** — one entry per authoritative member, deterministically ordered.
  **Proposed:** when a mapped key is declared, sort by the canonical bytes of that key.
  The duplicate-key question is **settled, not open**: declared mapped keys are unique
  within committed membership and duplicates fail the expansion before mapped children
  become eligible. Keys are optional, so ordering for unkeyed populations remains
  **OPEN**; ordinal is one candidate but must not become accidental durable identity.
- **`key`** — mapped key when declared; explicit `null` otherwise.
- **`ordinal`** — **OPEN.** Ordinal is settled as ordering/display metadata and explicitly
  not the sole durable identity; what it means across retries and revenance, and whether
  it belongs in the semantic record rather than only provenance, remains undecided.
- **`item`** — the mapped semantic collection member that drove this occurrence. The total
  population must retain enough semantic item information for downstream analysis to
  identify what was actually evaluated, including when no successful output exists.
  **OPEN:** exact canonical representation/reference when the collection item itself is a
  structured value versus another immutable semantic value.
- **`disposition`** — the frozen closed vocabulary: `resolved`, `execution_failed`,
  `contract_failed`, `abandoned`, `skipped`. `pending` cannot appear: Gather closes only
  when every member is terminal.
- **`resolution`** — one entry per slot declared by the mapped Summon template, containing
  the member's `ActivationResolution` value or `null` when that slot did not participate
  in an `ActivationResolution`. `resolution`, rather than the generic name `slot`, keeps
  successful semantic output distinct from retained failed-attempt evidence.
- **`evidence`** — one retained-evidence entry per declared template slot, immutable
  semantic value reference or `null`. A non-null content reference is semantic population
  data and may be projected into downstream computation; the `Waking`/`WakingResult`
  observation identity that produced it remains provenance. **OPEN:** exact reference
  encoding. Retention/reclaim may change physical residency but must never rewrite this
  logical reference or the population content identity.
- **`disposition_detail`** — typed registered terminal-detail facts, `null` on `resolved`.
  The neutral name avoids treating `skipped` or `abandoned` as necessarily a "failure".
  **OPEN:** the registered detail sub-classes and whether a detail object also contains
  semantic evidence references beyond the exhaustive `evidence` map.

## Source linkage belongs to provenance, not population content

Every causal visit to a declared expansion site creates a new `ExpansionInstance`, and the
settled semantics treat incidental run identities — `ExpansionInstanceId`,
`MappedOccurrenceId`, `ActivationId`, `WakingId` — as provenance by default so they do not
contaminate exact reuse.

The strongest current proposal is therefore that `GatherPopulation` contains **neither**
the runtime `ExpansionInstanceId` **nor** the authored expansion-site name. Two separate
sites or visits that produce the same canonical semantic population should converge to the
same population content identity.

The UUIDv7 provenance manifest carries the observation-specific relationship instead:

```text
ExpansionInstance / authored site
        |
        | provenance manifest
        v
GatherPopulation digest
```

The manifest also carries occurrence/Activation/Waking identities and cross-references the
same semantic item/output/evidence values. The semantic record remains exactly
reconstructable from the manifest while source identity stays outside the content value.
This pure-content split is now the preferred design; M4 still freezes the exact manifest
cross-reference fields.

## How values are referenced

Inside the record, engine-known immutable semantic values are referenced **by content
digest**. The record is engine-side durable history; digests are its natural vocabulary.

This does not weaken the rule that a shell command never dereferences CAS identities. That
rule governs the *workflow-facing materialization boundary*: a downstream Summon binds a
named Gather output through ordinary `input`, and GIWRI materializes the referenced values
into that consumer's private execution view as ordinary files and directories. CAS presence
is never ambient authority. Digests in the durable record and digests in a process's
execution view are different questions, and only the second is forbidden.

## Projection identity

The default projection — resolved member values plus declared mapped keys, per the freeze
requirements — is a **derived view** over the total record, not a different population.
Because projection is narrowing, the minimal default may legitimately omit failed members'
additional facts even though those members remain present in the authoritative population
record. A consumer that cares about failure membership, counts, dispositions, mapped
items, ordering, or retained evidence must bind a projection carrying those facts.

A projection is its own canonical value under its own digest domain and therefore has
whatever value identity its projected content has; the population record ID remains the
total one. Reuse envelopes bind projection-derived values — no downstream code may inspect
unbound population facts out-of-band. The exact projection-record shape is **OPEN**.

## Digest domain

The reserved name is `gather-population`, context `giwri:v1:gather-population`.

Note, contrary to earlier assumption: this domain is **already present** in
`DigestDomain` (`crates/giwri-core/src/digest.rs`) and covered by its context test. It is
reserved but unused — no encoder exists. Freezing at M4 adds the encoder, not the domain.

## Checklist: decisions M4 freezing must make

1. Confirm the pure-content linkage rule: neither authored expansion-site name nor
   `ExpansionInstanceId` belongs in `GatherPopulation`; the provenance manifest owns both
   source linkage and observation identity.
2. Member ordering for unkeyed expansions.
3. Whether `ordinal` belongs in the semantic record at all, and its meaning across retries
   and revenance.
4. Exact canonical representation/reference for the mapped `item`.
5. The retained-evidence semantic-reference encoding, with identity independent of
   physical retention/residency.
6. The registered `disposition_detail` sub-classes and whether detail records contain
   evidence references in addition to the exhaustive evidence map.
7. The exact default- and richer-projection record shapes and their digest domains.
8. Whether `cardinality` or other derivable aggregates are serialized or canonically
   derived.
