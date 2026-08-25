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

> **Every authoritative member appears exactly once. A resolution or candidate-evidence entry that did not participate is an explicit JSON `null`, never an omitted key.**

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
      "disposition_detail": {
        "code": "nonzero_exit",
        "terminal_evidence": { "exit_code": 2 }
      }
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
  **OPEN**. A strong candidate is to canonicalize the population as a multiset of semantic
  member records — sorting by canonical semantic member bytes while preserving duplicate
  multiplicity — rather than importing source ordinal merely to obtain an order. This is
  valid only if collection order is not itself part of the mapped semantic item; M4 must
  settle that boundary explicitly.
- **`key`** — mapped key when declared; explicit `null` otherwise.
- **`ordinal`** — **OPEN.** Ordinal is settled as ordering/display metadata and explicitly
  not the sole durable identity. The current sketch shows it to keep the question visible,
  but the preferred direction is that ordinary source/scheduler ordinal remains provenance
  unless a workflow deliberately makes ordering semantic. If M4 excludes it from the
  semantic population, it must also disappear from the canonical member bytes above.
- **`item`** — the mapped semantic collection member that drove this occurrence. The total
  population must retain enough semantic item information for downstream analysis to
  identify what was actually evaluated, including when no successful output exists.
  **OPEN:** exact canonical representation/reference when the collection item itself is a
  structured value versus another immutable semantic value.
- **`disposition`** — the frozen closed vocabulary: `resolved`, `execution_failed`,
  `contract_failed`, `abandoned`, `skipped`. `pending` cannot appear: Gather closes only
  when every member is terminal. The semantic population carries the terminal class, not
  the wall-clock timestamp at which the authoritative disposition record was observed.
- **`resolution`** — one entry per slot declared by the mapped Summon template, containing
  the member's `ActivationResolution` value or `null` when that slot did not participate
  in an `ActivationResolution`. `resolution`, rather than the generic name `slot`, keeps
  successful semantic output distinct from retained failed-attempt evidence.
- **`evidence`** — one retained **candidate-slot evidence** entry per declared template
  slot, immutable semantic value reference or `null`. A non-null content reference is
  semantic population data and may be projected into downstream computation; the
  `Waking`/`WakingResult` observation identity that produced it remains provenance.
  **OPEN:** exact reference encoding. Retention/reclaim may change physical residency but
  must never rewrite this logical reference or the population content identity.
- **`disposition_detail`** — typed registered terminal-detail facts, `null` on `resolved`.
  The neutral name avoids treating `skipped` or `abandoned` as necessarily a "failure".
  Terminal/detail evidence such as process status, contract-validation facts, or structured
  abandonment reason belongs here when it is part of the closed typed detail vocabulary;
  it is distinct from the declared-slot candidate values in `evidence`. The same semantic
  content reference should not be serialized redundantly in both places merely because it
  helped classify the terminal outcome. **OPEN:** exact registered detail subclasses and
  exact terminal-evidence encoding.

## Source linkage belongs to provenance, not population content

Every causal visit to a declared expansion site creates a new `ExpansionInstance`, and the
settled semantics treat incidental run identities — `ExpansionInstanceId`,
`MappedOccurrenceId`, `ActivationId`, `WakingId` — as provenance by default so they do not
contaminate exact reuse.

`GatherPopulation` therefore contains **neither** the runtime `ExpansionInstanceId` **nor**
the authored expansion-site name. Two separate sites or visits that produce the same
canonical semantic population are allowed to converge to the same population content
identity.

The UUIDv7 provenance manifest carries source linkage and observation identity instead:

```text
ExpansionInstance / authored site
        |
        | provenance manifest
        v
GatherPopulation digest
```

The reference is intentionally one-way in semantic payload. The provenance manifest
authoritatively references the `GatherPopulation` content identity; the pure-content
`GatherPopulation` does not contain a provenance-manifest UUID. Reverse navigation from a
population digest to one or more manifests is a derived index/query, not a field whose
presence could destroy convergence when several observations share the same population.

The manifest also identifies mapped occurrences, Activations, Wakings/results, timing and
origin facts, and the authoritative semantic item/output/evidence records used to derive
the population. Source linkage is a structural/provenance reference, not itself an
"observation identity"; the runtime UUIDs are observation identities.

A conformance reconstruction starts from a provenance manifest **plus the authoritative
record closure it references**. That closure must deterministically reproduce byte-identical
canonical `GatherPopulation` content. The manifest need not duplicate every semantic value
reference in its own fields merely to make this check possible.

The association commits atomically after all referenced semantic content is durable. If an
identical `GatherPopulation` already exists, a later observation reuses that content value
and commits a new manifest→population association rather than manufacturing a second copy
or forcing the population to point back at the new manifest.

## Observation facts excluded from ordinary population content

Wall-clock timestamps, `ExpansionInstanceId`, occurrence/Activation/Waking identities,
executor identity, and other observation-local facts stay in provenance by default. In
particular, the authoritative terminal-disposition record may carry a timestamp while the
corresponding `GatherPopulation` member carries only the semantic disposition and typed
semantic detail. Otherwise identical populations observed at different times would fail to
converge.

A workflow may deliberately project provenance when observation identity or timing itself
is experimental input. That explicit projection then correctly changes downstream semantic
identity; these facts are never ambient population context.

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
items, ordering, retained evidence, or terminal-detail evidence must bind a projection
carrying those facts.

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

1. Exact manifest→population association fields and derived reverse-index representation;
   `GatherPopulation` itself contains no source/provenance identity.
2. Member ordering for unkeyed expansions, including whether canonical semantic-multiset
   ordering is valid or collection order must sometimes be explicitly semantic.
3. Whether `ordinal` belongs in the semantic record at all, and its meaning across retries
   and revenance; preferred default is provenance-only unless deliberately semantic.
4. Exact canonical representation/reference for the mapped `item`.
5. The retained candidate-slot-evidence semantic-reference encoding, with identity
   independent of physical retention/residency.
6. The registered `disposition_detail` subclasses and exact typed terminal-evidence
   encoding, without redundant duplication of candidate-slot evidence.
7. The exact default- and richer-projection record shapes and their digest domains.
8. Whether `cardinality` or other derivable aggregates are serialized or canonically
   derived.
9. Conformance fixture details proving manifest + referenced authoritative record closure
   reconstructs byte-identical population content while excluding observation timestamps
   and runtime identities.
