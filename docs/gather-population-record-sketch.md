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

## Anchor 1: the two-layer identity rule

> **Authored-document records preserve omission. Canonical engine-semantic records are total.**

A normalized *document* record identifies the authoring. An author writing out an
explicit default is a real revision difference, so `document_normalization.rs` leaves an
omitted field absent and does not fill defaults.

A canonical *engine semantic* record that gets hashed — the elaborated graph today, this
population record tomorrow — is **total**: no absent fields, every default resolved and
stated, every unavailability explicit. Annotating a previously-implicit default therefore
never moves a semantic content identifier. Content identifiers are computed from
canonically encoded, semantically relevant data; totality is what makes "semantically
relevant" a property of the record rather than of the author's typing.

## Anchor 2: the V1 population's identity is the total enumeration, nulls included

> **Every authoritative member appears exactly once. A slot value or evidence entry that
> did not participate is an explicit JSON `null`, never an omitted key.**

Projection and narrowing decide only which data receives named handles for further
processing in the Ritual. They never change the canonical population content ID. A
zero-cardinality expansion is a valid complete population and produces a valid total
record with an empty member list.

## Record sketch, version 1

Canonical encoding follows the settled contract: RFC 8785 (JCS) bytes, BLAKE3 under a
per-domain context of the form `giwri:v1:<kebab>`, and the record-encoding marker
`"schema": 1` inside the digested bytes so the layout version travels with the content.

```json
{
  "schema": 1,
  "expansion_site": "runs",
  "cardinality": 3,
  "member": [
    { "key": "alpha", "ordinal": 0, "disposition": "resolved",
      "slot": { "log": null, "result": "file-content:blake3:1f0a…" },
      "evidence": { "log": null, "result": null }, "failure": null },
    { "key": "beta", "ordinal": 1, "disposition": "execution_failed",
      "slot": { "log": null, "result": null },
      "evidence": { "log": "tree:blake3:9c31…", "result": null },
      "failure": { "code": "nonzero_exit" } },
    { "key": "gamma", "ordinal": 2, "disposition": "skipped",
      "slot": { "log": null, "result": null },
      "evidence": { "log": null, "result": null },
      "failure": { "code": "upstream_not_activated" } }
  ]
}
```

Field by field:

- **`schema`** — the record-encoding marker, per the existing convention. Not the
  authored surface version.
- **`expansion_site`** — **OPEN.** How the record links to its expansion site is
  undecided; the example shows the stable authored site name.
- **`cardinality`** — exact authoritative membership count, stated even though it is
  derivable, because a total record states its facts rather than implying them.
- **`member`** — one entry per authoritative member, deterministically ordered. **Proposed:**
  sorted by the canonical bytes of the mapped key, matching the `canonical_set` rule
  already used for every other canonical list. The duplicate-key question is **settled,
  not open**: `control-execution-semantics.md` requires a declared mapped key to be unique
  within committed membership, and duplicates fail the expansion before any mapped child
  becomes eligible. But keys are *optional*, so key-ordering is undefined for unkeyed
  expansions — **OPEN**, and the likely fallback is ordinal.
- **`key`** — mapped key when declared; explicit `null` otherwise.
- **`ordinal`** — **OPEN.** Ordinal is settled as ordering/display metadata and explicitly
  not the sole durable identity; what it *means* across retries and revenance, and whether
  a semantic record may carry it at all without importing scheduler facts, is undecided.
- **`disposition`** — the frozen closed vocabulary: `resolved`, `execution_failed`,
  `contract_failed`, `abandoned`, `skipped`. `pending` cannot appear: gather closes only
  when every member is terminal.
- **`slot`** — one entry per slot declared by the mapped Summon template, value or `null`
  when that slot did not participate in an `ActivationResolution` for this member.
- **`evidence`** — one retained-evidence entry per declared slot, reference or `null`.
  **OPEN:** the evidence reference encoding, which interacts with retention/residency —
  a retained-evidence reference must not encode physical placement, and a record whose
  identity depended on whether evidence was still resident would be unstable.
- **`failure`** — the closed failure-detail facts; `null` on `resolved`. **OPEN:** the
  registered detail sub-classes for skipped/failed members, and whether the detail record
  carries evidence references or only codes.

### Expansion-site linkage is the sharpest open tension

Every causal visit to a declared expansion site creates a new `ExpansionInstance`, and the
settled semantics treat incidental run identities — `ExpansionInstanceId`, `OccurrenceId`,
`ActivationId` — as provenance by default, precisely so they do not contaminate reuse.
Naming the `ExpansionInstanceId` in the semantic record would make two identical
populations produced by two visits non-convergent, defeating the deduplication the
content-derived identity exists to provide. Naming only the structural site keeps
convergence but leaves the record unable to say *which* visit it describes — a job the
UUIDv7 provenance manifest already holds, and the two commit as one transactional unit
with explicit cross-references. The sketch therefore leans structural, but the decision
is **OPEN** until M4.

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
requirements — is a **derived view** over the total record, not a different population. A
projection is its own canonical value under its own digest domain and therefore has
whatever value identity its projected content has; the population record ID remains the
total one. Reuse envelopes bind projection-derived values, so a consumer that needs
counts, dispositions, or ordering must bind a projection carrying them. The exact
projection-record shape is **OPEN**.

## Digest domain

The reserved name is `gather-population`, context `giwri:v1:gather-population`.

Note, contrary to earlier assumption: this domain is **already present** in
`DigestDomain` (`crates/giwri-core/src/digest.rs`) and covered by its context test. It is
reserved but unused — no encoder exists. Freezing at M4 adds the encoder, not the domain.

## Checklist: decisions M4 freezing must make

1. Expansion-site linkage: structural site reference versus `ExpansionInstanceId`
   observation identity.
2. Member ordering for unkeyed expansions (canonical-key sort has no input).
3. Whether `ordinal` belongs in a semantic record at all, and its meaning across retries
   and revenance.
4. The retained-evidence reference encoding, and its interaction with
   retention/residency so that identity never depends on physical placement.
5. The registered failure-detail sub-classes for skipped and failed members, and whether
   detail records carry evidence references.
6. The exact default-projection record shape and its digest domain.
7. Whether `cardinality` and any other derivable aggregate are stated or omitted — the
   totality anchor argues stated; economy argues derived.
