# History identity vocabulary

**Status:** accepted architecture vocabulary as of 2026-08-26. Exact CLI syntax, API names, storage record shapes, and identifier encodings remain subject to their own freezes.

GIWRI uses several related but independent history domains. The vocabulary below separates the enduring identity of an evolving workflow, immutable authored revisions, named maintained continuations, project-state history, execution traversal, and external source control.

The central rule is:

> **A Grimoire is the enduring history envelope; a Ritual is what is authored and executed; a RitualRevision is one immutable historical observation of that Ritual.**

## Grimoire

A **Grimoire** is the enduring historical identity envelope for one evolving workflow.

A Grimoire has a stable durable identity, `GrimoireId`. Its Ritual may be revised repeatedly over time; those immutable authoring observations form the Grimoire's RitualRevision history graph. A Grimoire may also have several concurrently maintained Bloodlines through that graph.

A Grimoire is **not** a collection or category of several unrelated Rituals. An earlier exploratory proposal on the `docs/vcs-interop-and-lifecycle-hooks` branch used Grimoire for a family of related Rituals; that meaning is superseded by this accepted vocabulary and must be reconciled before that draft is promoted or merged.

Conceptually:

```text
Grimoire G
    |
    +-- RitualRevision R42
    |        |\
    |        | +-- RitualRevision R44
    |        +---- RitualRevision R43
    |                  \
    +------------------- RitualRevision R45

    Bloodline "stable"     -> Scion R45
    Bloodline "experiment" -> Scion R44
```

`GrimoireId` names the enduring entity. It does not name one revision and is not inferred from the revision graph.

## Ritual

A **Ritual** is the authored workflow definition/content that GIWRI can normalize, elaborate, pin, and execute.

The normalized Ritual digest is the semantic content identity of that authored Ritual under the normalized-definition domain. Content identity and historical observation identity are deliberately different.

Two independent authoring observations may therefore contain semantically identical Rituals:

```text
RitualRevision R51 --\
                     +--> normalized Ritual digest X
RitualRevision R78 --/
```

The digest answers whether the Ritual content is the same. It does not answer whether the historical authoring observation is the same.

> **Exact-content equality establishes content correspondence only. It does not establish causal, authoring, transport, lineage, or historical provenance. Provenance requires an authoritative provenance fact.**

This applies both to normalized semantic identity and, more strongly, to exact authored byte identity. Seeing the same bytes in R51 and R78 permits GIWRI to report that correspondence; it does not permit GIWRI to claim that either revision originated from the other.

## RitualRevision

A **RitualRevision** is one immutable historical authoring observation within a Grimoire.

Its `RitualRevisionId` is the durable observation identity of that event. The M1 implementation called this record `DefinitionRevision` and its identity `DefinitionRevisionId`; those names were transitional implementation vocabulary and migrated to `RitualRevision` / `RitualRevisionId` with the history model in M2 slice S7.

The settled observation/content split remains unchanged:

- `RitualRevisionId` identifies the historical authoring observation;
- the exact authored document snapshot digest identifies the source bytes observed;
- the normalized Ritual digest identifies the authored Ritual's normalized semantic content;
- parent `RitualRevisionId` values define immutable revision ancestry.

A RitualRevision may therefore be historically distinct even when every semantic content digest it references is identical to another revision.

### RitualRevision ancestry is strictly intra-Grimoire

Every RitualRevision belongs to exactly one Grimoire, and every RitualRevision parent named by that revision must belong to the same Grimoire.

> **RitualRevision parent edges never cross a Grimoire boundary.**

Multiple parents remain legal for explicit reconciliation within one Grimoire, but a revision in Grimoire A cannot name a revision in Grimoire B as its parent. This keeps the Grimoire boundary meaningful: its RitualRevision graph is self-contained historical ancestry rather than a graph that can silently absorb another enduring workflow identity.

Cross-Grimoire relationships are represented separately as provenance, derivation, or correspondence facts. They do not become RitualRevision parentage.

## Bloodline and Scion

A **Bloodline** is one named maintained continuation through a Grimoire's RitualRevision graph. Its durable identity is `BloodlineId`.

A **Scion** is the RitualRevision currently nominated by one Bloodline when that Bloodline's selection frontier is unambiguous.

Scion is explicit selection authority. It is never inferred from:

- wall-clock recency;
- UUID ordering;
- filesystem ordering;
- absence of descendants;
- graph-leaf status;
- a globally "latest" RitualRevision.

Recording a valid RitualRevision and advancing a Bloodline's Scion are separate operations and separate authorities. A newly recorded child revision remains valid history even if advancing one Bloodline to that revision is not requested.

Concurrent advancement from the same observed Bloodline frontier does not erase one claimant or pick a last writer. It creates valid divergent authority state with **rival Scion claimants**. Until that succession is explicitly reconciled, the named Bloodline does not resolve to one RitualRevision for ordinary invocation.

The canonical user-facing explanation may say:

> **The bloodline has rival scions. Its succession must be settled before invocation.**

This wording uses Bloodline, Scion, succession, and invocation in their technical senses while retaining the project's metaphor. More playful lore such as duels or rival heirs belongs in explanatory/porcelain material rather than the semantic operation name.

Reconciliation may select one existing claimant or first record a new intra-Grimoire RitualRevision that reconciles the rivals and then select it. The authority model does not require textual merging; it only requires explicit resolution of the divergent selection frontier.

This is why the M1 `RegisteredRitual.head` representation is transitional. It currently combines revision recording with one compare-and-set continuation pointer; the eventual model must not be implemented as a simple field rename from `head` to `scion`.

## Alcove and imported Ritual

An **Alcove** is a typed empty place a shared parent Ritual declares by its contract alone, and an **imported Ritual** is the Ritual a project binds to fill it ([`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md)). Each stays an ordinary Ritual in its own Grimoire, and composing them is a **cross-Grimoire reference**, not derivation or ancestry: no RitualRevision is recorded for a composition, and a composed run pins its fills by text.

## Cross-Grimoire derivation and forking

Strict intra-Grimoire ancestry does not mean Grimoires are isolated from one another.

GIWRI should support explicit operations that create a new Grimoire from material or history associated with an existing Grimoire. The primary planned case is **forking a new Grimoire from an existing RitualRevision**.

Conceptually:

```text
Grimoire A
    R10 -> R11 -> R12
                 |
                 |  explicit fork provenance
                 v
Grimoire B
    R1' -> R2' -> ...
```

The new Grimoire receives a new `GrimoireId`. Its root RitualRevision is a root of the new Grimoire's ancestry graph and therefore has no cross-Grimoire RitualRevision parent. Instead, a separate authoritative provenance/correspondence fact records that Grimoire B (or its root RitualRevision) was forked or derived from Grimoire A / R12.

This distinction keeps two operations separate:

```text
new Bloodline from an existing RitualRevision
    -> another maintained continuation inside the same Grimoire

new Grimoire from an existing RitualRevision
    -> new enduring workflow-history identity with explicit cross-Grimoire provenance
```

Future cross-Grimoire operations may include import, extraction, derivation, or explicit correspondence/reconciliation workflows. Their exact record family, CLI spelling, and whether several operations share one generalized derivation record remain open. The frozen boundary is that none of them may smuggle cross-Grimoire ancestry into `RitualRevision.parents`.

### Copying and forking a project follow the same pattern

A project carries its own durable identity, `ProjectId`, minted once by `giwri init` and declared in `giwri.toml`. It is not a history entity — it does not sit in the Grimoire/RitualRevision/Bloodline graph above — but it answers the same question that pattern exists to answer for a Grimoire: is this the same enduring thing, or a new one derived from it? The law is the Grimoire fork pattern applied one level up.

> **A copy preserves the identity; a fork mints a new one and records derivation.**

`cp -r`, a clone, a restored backup, and a deliberate fork are indistinguishable to the filesystem — intent is not observable at copy time — so the default must be chosen, and it is preservation. A byte-for-byte copy of a project directory keeps the same `ProjectId`, exactly as `RitualRevisionId`, `GrimoireId`, and every other durable identity in `giwri-domain` survive a copy unchanged. This is the recoverable default: an undeclared fork reads as one project with a confusing history, which can be sorted out later, where a copy that silently minted a new identity fragments analysis irreversibly and announces nothing.

A deliberate fork is the opposite of a silent copy: it is an explicit act that mints a new `ProjectId` and records a separate provenance fact naming the project it was forked from, following exactly the shape a Grimoire fork already uses above — new identity, plus a fact naming the original, never a claimed edge in the identity's own ancestry. No such command exists yet; `giwri init` only mints an identity for a project that has none. The law is recorded now because its shape is settled, and it is asserted by a test only once something exists to perform it.

## Project-state history: Chronicle and Quill

Project-state history is a separate state domain.

A **Chronicle** is a named maintained history through immutable ProjectState history. A **Quill** is the ProjectState revision currently nominated by that Chronicle.

Chronicle/Quill and Grimoire/Bloodline/Scion are structurally analogous but operationally independent:

```text
project-state history
    Chronicle "baseline" -> Quill P42

workflow-definition history
    Grimoire G
        Bloodline "stable" -> Scion R51
```

Moving a Chronicle's Quill does not move a Bloodline's Scion. Recording or selecting a RitualRevision does not move a Chronicle. A graph instance may explicitly pin a particular combination of workflow-definition and project-state identities without creating an ownership relationship between those histories.

## Execution vocabulary

**Strand** is reserved for execution-side graph traversal/path vocabulary. It does not name a workflow-definition history or project-state history.

## External source control

External source-control history is another independent state domain. GIWRI may interoperate with Git, preserve Git provenance, or publish to Git-backed destinations, but Git references do not define Grimoire, Bloodline, Scion, Chronicle, or Quill identity.

GIWRI-owned history vocabulary should remain distinct from source-control vocabulary so eventual Git integration can discuss both systems without ambiguity.

## Identity summary

| Concept | Identity role |
| --- | --- |
| **Grimoire / `GrimoireId`** | enduring workflow-history entity across all revisions |
| **Ritual** | authored workflow definition/content |
| **RitualRevision / `RitualRevisionId`** | one immutable historical authoring observation |
| **normalized Ritual digest** | semantic content identity of the authored Ritual |
| **Bloodline / `BloodlineId`** | one named maintained continuation through a Grimoire's revision graph |
| **Scion** | RitualRevision nominated by a resolved Bloodline frontier; divergent frontiers may contain rival claimants |
| **Chronicle** | named maintained ProjectState history |
| **Quill** | ProjectState revision currently nominated by one Chronicle |
| **Strand** | execution-side traversal/path vocabulary |
| **`ProjectId`** | the project's own durable identity, not a history entity; the attribution every authority-bearing observation carries |

The useful questions therefore have different answers:

```text
which enduring workflow history is this? -> GrimoireId
which exact authoring observation?       -> RitualRevisionId
which exact Ritual semantics?            -> normalized Ritual digest
which maintained workflow continuation?  -> BloodlineId
where does that Bloodline currently point? -> Scion, or divergent rival claimants
which maintained project-state history?  -> Chronicle
where does that Chronicle currently point? -> Quill
which project was this observation attributed to? -> ProjectId, carried on the observation's `AuthorityContext`
```

## Current M1 implementation and later surface migration

**Status as of M2 slice S7: this migration has landed.** The section below records what was intended and is kept because it names the reasoning; it no longer describes the implementation. `giwri-domain` no longer defines `WorkflowLineageId` or `DefinitionRevisionId`, and `RegisteredRitual.head` does not exist — selection is derived from `BloodlineAdvance` history, exactly as the paragraph below requires.

PR #16 predates this accepted vocabulary and deliberately exposed an unstable authoring/history surface. Its names were accurate descriptions of the as-built implementation, not the final conceptual model.

The implementation terminology migration was:

```text
WorkflowLineageId    -> GrimoireId
DefinitionRevision   -> RitualRevision
DefinitionRevisionId -> RitualRevisionId
```

The current single `RegisteredRitual.head` has no one-field destination because the final model separates immutable RitualRevision recording from Bloodline/Scion advancement.

The history-model implementation must also enforce that every RitualRevision parent belongs to the same Grimoire as the child. Cross-Grimoire fork/derivation provenance belongs in a separate relationship record.

The current CLI surface:

```text
giwri ritual {track,status,record,snapshot,import,verify}
```

has not yet been validated by sustained real use and remains transitional. The accepted vocabulary does not by itself require churning those mutation commands; their eventual Grimoire/Bloodline-oriented names remain subject to their own empirical surface decision.

### Recorded workflow-history queries

Durable workflow-history explanations join the existing `giwri why` question family directly, using the queried authority-bearing entity as the question noun:

```text
giwri why grimoire <grimoire-id>
giwri why ritual-revision <ritual-revision-id>
giwri why bloodline <bloodline-id>
```

There is no additional `history` prefix: `why` already spans distinct evidence domains, and a typed noun makes the authority being explained explicit. `ritual-revision` is intentional rather than `ritual`; Ritual names the authored workflow and is already used by static document questions and the transitional mutation family. A Bloodline query explains its recorded advancement frontier, including unselected or rival-claimant states; Scion remains a derived result, not a queryable stored authority. These names settle only the durable workflow-history query nouns and their typed IDs. They do not freeze mutation-command names, Chronicle/Quill queries, or other future history domains.
