# RitualRevision tethering semantics

**Status:** accepted architecture companion as of 2026-08-26. Exact persisted attachment/resolution record shapes, CLI spelling, and implementation layout remain subject to their own freezes.

This document defines how immutable RitualRevisions belong to a Grimoire, how their ancestry may be known or unresolved, and how that state interacts with Bloodlines. It extends `history-identity-vocabulary.md` and `bloodline-advancement-semantics.md`.

The central laws are:

> **Every RitualRevision belongs to exactly one Grimoire. A Grimoire-less RitualRevision is unrepresentable.**

> **Tethered means that a RitualRevision has authoritative placement in its Grimoire's root-connected revision ancestry. Untethered means that the revision belongs to the Grimoire but its placement into that ancestry remains unresolved.**

> **Bloodlines traverse the tethered RitualRevision ancestry graph. An untethered RitualRevision cannot be selected by or attached to a Bloodline.**

> **Tethering records ancestry authority only. It never advances a Bloodline or moves a Scion.**

> **Missing local ancestry data is not untethered ancestry. Storage availability and historical placement are separate facts.**

---

## 1. Grimoire membership is mandatory and singular

A RitualRevision is always an immutable historical authoring observation **within one Grimoire**.

Therefore:

```text
RitualRevision R42
    grimoire = G
```

is valid, while a durable record equivalent to:

```text
RitualRevision R42
    grimoire = null
```

is not part of the model.

This does not require every preserved definition payload to already be a RitualRevision. Raw definition content may be preserved before its historical interpretation is settled. But once GIWRI records a value as a RitualRevision, that observation has exactly one `GrimoireId`.

An import with no trustworthy prior Grimoire identity may therefore establish a new Grimoire root. If trustworthy evidence identifies an existing Grimoire but the imported revision's ancestry within that Grimoire is unresolved, the revision may instead be represented there as untethered.

A RitualRevision never migrates between Grimoires. Cross-Grimoire derivation creates a new RitualRevision in the destination Grimoire and records the relationship separately under the accepted fork/derivation model.

---

## 2. Bloodline participation is many-to-many and extrinsic

A RitualRevision does not own one `bloodline` field and does not intrinsically belong to exactly one Bloodline.

Several Bloodlines in the same Grimoire may pass through or nominate the same RitualRevision at different points in their maintained histories:

```text
Grimoire G

R1 -> R2 -> R3
      |
      +-- Bloodline "stable"
      +-- Bloodline "experiment"
```

The intrinsic ownership relation is:

```text
RitualRevision -> exactly one Grimoire
```

The maintained-history relation is instead represented by Bloodline advancement events:

```text
Bloodline -> selects/traverses zero or more RitualRevisions over time
RitualRevision -> may be selected/traversed by zero or more Bloodlines
```

This preserves the accepted separation between immutable revision ancestry and Bloodline selection ancestry.

---

## 3. Tethered means authoritative placement in root-connected ancestry

The previous M1 `bound` / `unbound` terminology mixed several ideas. The accepted history model uses **tethered** / **untethered** specifically for RitualRevision placement in one Grimoire's revision ancestry.

A RitualRevision is **tethered** when GIWRI has authoritative ancestry sufficient to place it in the Grimoire's root-connected revision graph.

For an ordinary descendant:

```text
root R1 -> R2 -> R3
```

R3 is tethered because its ancestry connects authoritatively through same-Grimoire parent relationships to the Grimoire root.

The legitimate Grimoire root is itself tethered. Its lack of parents is an affirmative root fact, not missing ancestry.

A RitualRevision is **untethered** when it belongs to the Grimoire and its exact authored content/history observation is preserved, but GIWRI cannot yet authoritatively place that revision into the Grimoire's root-connected ancestry.

Untethered is therefore missing historical interpretation of placement, not missing revision identity or missing Grimoire identity.

---

## 4. Untethered components may preserve internal ancestry

Untetheredness need not mean one isolated revision.

GIWRI may know a local sequence or component exactly while not knowing how that component attaches to the established Grimoire ancestry:

```text
root-connected ancestry

R40 -> R41 -> R42
             |
             X  unresolved boundary
             |
D43 -> D44 -> D45
```

The parent relationships inside `D43 -> D44 -> D45` may be authoritative. What is unresolved is the attachment of that component to the root-connected ancestry.

In that case the whole disconnected component is untethered with respect to the Grimoire. Descendants need not each carry an independent user-facing ambiguity: their untethered state can be derived from the unresolved attachment boundary above them.

This means disconnected components do **not** require a separate top-level ontology in V1. They are a natural consequence of the tethering rule. Dedicated machinery may still be useful for indexing, inspection, or later reconciliation, but it is not required to define a second semantic state.

---

## 5. Missing local parents are not untethered ancestry

A decentralized or payload-sparse replica may know exact parent identities while not currently possessing all of the referenced records locally.

For example:

```text
R45.parents = [R44]
R44 is not hydrated on this machine
```

This is **not** by itself an untethered revision. The ancestry claim is known; local availability is incomplete.

Likewise, a replica that has authoritative ancestry metadata but lacks some exact authored definition payloads is payload-sparse, not genealogically ambiguous.

The model must therefore keep separate:

```text
tethering / ancestry placement
    historical semantic fact

local record or payload availability
    storage / replication fact
```

Verification may report incomplete authoritative closure or unavailable payload according to the relevant storage rules without rewriting the revision's tethering status.

---

## 6. Ambiguous candidate ancestry remains untethered

Imports, recovered history, or independently evolved replicas may provide evidence suggesting several possible attachments for an untethered revision or component.

Candidate correspondence is evidence, not ancestry authority.

GIWRI may preserve facts such as:

```text
component D43...
possible attachment evidence:
    R42
    R39
```

without pretending either candidate is already a parent.

A multi-parent RitualRevision is legitimate only when the authoring/reconciliation history actually establishes multiple parents. **Ambiguity among possible placements must not be converted into multiple-parent ancestry merely to make the graph connected.**

Until an explicit ancestry reconciliation resolves the boundary, the component remains untethered.

---

## 7. Untethered revisions cannot participate in Bloodlines

A Bloodline is a named maintained path through one Grimoire's revision ancestry. Its advancement events may skip intermediate descendants, but each selected target must have a truthful ancestry path in that Grimoire.

Therefore an untethered RitualRevision cannot:

- be the Scion of an existing Bloodline;
- be the root target of a newly created Bloodline;
- be an ordinary Bloodline advancement target;
- resolve a rival-Scion succession.

The revision remains valid preserved history and may be inspected, compared, reconciled, or used as evidence. What it lacks is the authoritative ancestry needed to participate in maintained continuation.

Once its ancestry is explicitly reconciled and the revision/component becomes tethered, ordinary Bloodline operations may select it subject to the advancement laws. Tethering does not itself perform that selection.

---

## 8. Root versus unresolved boundary must be representationally distinct

A future schema must never make these two states indistinguishable:

```text
parents = []
    because this is the accepted root of Grimoire G

parents unresolved
    because GIWRI does not know where this imported/recovered component attaches
```

The current M1 `binding` field partially carries this distinction, but its exact representation is transitional.

The durable history model needs an explicit way to distinguish affirmative root ancestry from unresolved attachment. Exact encoding remains open.

---

## 9. Tethering must be resolved additively

RitualRevision records are immutable historical observations. Therefore later discovery of ancestry must not rewrite an old untethered record in place.

If a previously untethered component becomes placeable, GIWRI needs additive authoritative evidence that resolves its attachment while preserving the original observation.

Conceptually:

```text
before:

R42
 |
 X
 |
D43 -> D44 -> D45

later authoritative reconciliation:

R42
 |
 +---- D43 -> D44 -> D45
```

The exact machinery is still open. Plausible designs include a dedicated immutable ancestry-resolution/tether record or moving some parent-placement authority into a separate relation family. The chosen design must preserve the already-frozen laws:

- revisions remain immutable;
- ancestry remains strictly intra-Grimoire;
- ambiguity is not silently promoted to ancestry;
- copied authoritative facts reconverge idempotently;
- verification uses the same trusted primitives as ordinary access.

This attachment-record question is an implementation/schema decision, not an open question about what tethered and untethered mean.

---

## 10. Tethering and Bloodline disposition are separate operations

Tethering is intentionally minimal. Its authority ends when the missing ancestry placement has been recorded. A successful tether may make one or more newly tethered revisions eligible for Bloodline selection, but graph topology does not cause a Bloodline to be inherited and does not move any Scion automatically.

For example:

```text
Bloodline "stable" -> Scion R3

R1 -> R2 -> R3
             |
             X
             |
            D4 -> D5
```

After an authoritative tether connects `D4` beneath `R3`, the ancestry graph becomes:

```text
R1 -> R2 -> R3 -> D4 -> D5
```

The tether is complete at that point. `stable` still selects `R3` until a separate Bloodline advancement authority says otherwise.

A user-facing command may immediately inspect the newly established graph and **offer** relevant Bloodline actions. For a simple continuation those choices may include leaving the Bloodline unchanged or advancing it to an eligible descendant. If the newly tethered component branches, GIWRI may present multiple exact descendant candidates rather than guessing which tip should become the Scion. If the attachment diverges from an older revision in a Bloodline whose current Scion has advanced elsewhere, the existing stale-frontier and rival-Scion rules govern any explicit attempt to claim the new branch. Creating another Bloodline may also be an appropriate explicit choice.

Several Bloodlines may be relevant to the attachment point. Their dispositions are independent: advancing one does not imply advancing another.

The convenience interaction must preserve the authority boundary:

```text
record tether
    -> inspect newly enabled Bloodline choices
    -> optionally record a separate Bloodline Advance
```

The following behavior is frozen:

- recording a tether never records a Bloodline Advance implicitly;
- declining every offered Bloodline action is valid and leaves all Bloodlines unchanged;
- if the post-tether interaction fails, is cancelled, is exited, or otherwise does not successfully record an explicit Bloodline action, the truthful tether remains recorded and no Bloodline history changes;
- non-interactive operation without an explicit Bloodline instruction records only the tether and does not move a Scion;
- any selected Bloodline change is a separate immutable advancement observation governed by `bloodline-advancement-semantics.md`;
- failure to record that advancement does not roll back the already-recorded tether.

Interactive porcelain may present a selector after the tether finalizes. Machine-readable/non-interactive surfaces should instead report the available explicit follow-up actions, including enough structured information for a caller to construct or select a complete valid invocation, while refusing to choose among them automatically. Exact command spelling and JSON field names remain unfrozen.

This separation allows tethering to serve both ordinary continuation recovery and purely archaeological history repair. Recovering where a component belongs does not mean that a maintained Bloodline should necessarily adopt it.

---

A composed run ([`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md)) links only its parent's revision. Its fills are pinned by exact text in its effective configuration, not linked: composition is a reference to another Grimoire's Ritual, never ancestry, and nothing here changes for it.

## 11. Schema boundary

The following semantics are accepted:

- every RitualRevision has exactly one `GrimoireId`;
- a Grimoire-less RitualRevision is unrepresentable;
- preserved definition content may exist before it becomes a RitualRevision;
- a RitualRevision may participate in zero, one, or many Bloodlines over history;
- Bloodline participation is extrinsic selection history, not intrinsic revision membership;
- tethered means authoritative placement in the Grimoire's root-connected revision ancestry;
- the legitimate Grimoire root is tethered despite having no parents;
- untethered means Grimoire membership is known but ancestry placement into the root-connected graph remains unresolved;
- a disconnected component with known internal ancestry is untethered as a component when its attachment boundary is unresolved;
- missing local parent records/payloads do not by themselves imply untethered ancestry;
- candidate ancestry/correspondence evidence does not become authoritative parentage without explicit reconciliation;
- untethered RitualRevisions cannot participate in Bloodlines;
- affirmative root status and unresolved ancestry must be representationally distinct;
- later tethering must be additive rather than mutating an existing RitualRevision;
- tethering changes ancestry authority only and never changes Bloodline selection authority;
- becoming tethered may make revisions eligible for later explicit Bloodline operations but does not cause Bloodline inheritance;
- post-tether Bloodline disposition is optional and separate, and failure, cancellation, exit, or non-interactive omission of that disposition leaves Bloodline history and Scions unchanged.

Still open are the exact additive ancestry-resolution record shape, how component-level untethered state is indexed/materialized for efficient queries, the precise authoring/import CLI affordances, how actor/time/provenance fields attach to a tether-resolution event, and the exact interactive/structured rendering of post-tether Bloodline choices.