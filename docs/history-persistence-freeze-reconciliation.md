# History and persistence freeze reconciliation

**Status:** accepted architecture reconciliation as of 2026-08-27.  
**Scope:** reconcile transitional M1 history-storage text with the accepted Grimoire/Bloodline authority model, single-CAS/RecordRegistry boundary, project binding/storage sequencing, and crash/power-loss durability contract.  
**Non-goals:** choosing the V1 physical CAS backend, choosing the V1 RecordRegistry backend, defining shared-machine synchronization, freezing CLI spelling, or claiming that implementation conformance has already been demonstrated.

This document introduces no new architecture. It records the precedence required to read the current PR #16 documentation consistently after the architecture decisions made during review.

Where older text conflicts with this reconciliation or the accepted documents it cites, the newer accepted semantics win.

The authoritative companion documents are:

- [`history-identity-vocabulary.md`](history-identity-vocabulary.md);
- [`ritual-revision-tethering-semantics.md`](ritual-revision-tethering-semantics.md);
- [`bloodline-advancement-semantics.md`](bloodline-advancement-semantics.md);
- [`history-authority-record-shape-sketch.md`](history-authority-record-shape-sketch.md);
- [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md);
- [`observation-timing-semantics.md`](observation-timing-semantics.md);
- [`record-registry-semantics.md`](record-registry-semantics.md);
- [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md).

---

## 1. One immutable-content model: the CAS

GIWRI has one logical universe of immutable content: the logical CAS.

Canonical immutable record bodies use the same CAS as files, trees, normalized Rituals, collections, retained evidence, reports, and other immutable semantic values.

The historical identity of an authority-bearing observation remains distinct from its immutable record-body identity:

```text
RecordId / observation UUIDv7
        |
        v
RecordRegistry admission
        |
        v
ContentDigest<canonical-record-body>
        |
        v
logical CAS
```

Therefore older wording such as:

> a definition-revision record is not content-addressed

must be read precisely as:

> **the historical observation identity is not content-addressed. The canonical immutable record body is CAS-addressed by `ContentDigest`.**

Two independently created historical observations remain distinct UUIDv7 records even when their canonical semantic content corresponds. A copied historical observation retains its UUID and reconverges idempotently.

---

## 2. `RecordRegistry` supersedes `AuthorityStore`

The backend-neutral transactional admission role is named **`RecordRegistry`**.

Older architecture text that says `AuthorityStore` refers to this role and should not be interpreted as defining a second immutable blob store.

The irreducible durable relation is conceptually:

```text
RecordId -> ContentDigest<canonical-record-body>
```

with transactional admission, idempotent convergence, collision/integrity rejection, and whatever rebuildable indexes are needed for efficient queries.

Canonical record bodies remain in the CAS. The registry may physically cache fields or indexes, but it is not a second canonical home for immutable record bytes.

The current `giwri-lore::LoreStore` filesystem layout is transitional M1 implementation, not the permanent storage architecture.

---

## 3. History authority questions raised during PR #16 review are closed

The accepted history authority family is:

```text
Grimoire
RitualRevision
TetherResolution
Bloodline
BloodlineAdvance
GrimoireDerivation
```

The review decisions are:

1. **Grimoire root authority** lives only on `RitualRevision.ancestry = Root`. `Grimoire` carries no duplicate root pointer. Ordinary local Grimoire creation atomically admits the Grimoire and its initial Root RitualRevision.
2. **Untethered ancestry recovery** uses additive `TetherResolution` parent assertions. Multiple true parent assertions compose as ordinary multi-parent ancestry, subject to same-Grimoire and acyclicity rules. No `TetherReconciliation` family is required.
3. **Bloodline selection** uses sparse immutable `BloodlineAdvance` observations against an exact observed frontier. Scion state is derived, never a mutable head pointer.
4. **First Bloodline selection** uses `observed_frontier = []`.
5. **Bloodline frontier encoding** is a canonical sorted, duplicate-free array representing a semantic set. No redundant `GrimoireId` or advance-kind discriminator is required on `BloodlineAdvance`.
6. **Same-name Bloodlines after decentralized convergence** are valid ambiguous authority state. `BloodlineId` disambiguates; name-based interfaces must surface ambiguity rather than choose a winner. UI may recommend renaming one. Exact rename-history machinery remains deferred surface design.
7. **Cross-Grimoire derivation** is represented separately by `GrimoireDerivation`; RitualRevision parent ancestry remains strictly intra-Grimoire.
8. **Tethering never implicitly advances a Bloodline.** Any subsequent Bloodline selection is a separate optional observation.
9. **Principal, invocation cause, executor, authorship/source provenance, timing, and explanatory operation message remain independent dimensions.**

These are architecture decisions, not remaining review questions.

---

## 4. Project binding and physical deployment are settled at the architecture level

V1 project binding is ordinary `giwri.toml` configuration using authoritative IDs, for example:

```toml
[ritual.review]
grimoire = "<GrimoireId>"
default_bloodline = "<BloodlineId>"
```

A project consumes a Grimoire; it does not own the Grimoire's identity.

Physical deployment is sequenced as:

```text
V1
    portable/local CAS closure
    + portable/local RecordRegistry

later
    optional machine-shared replica/cache
    + shared CAS facilities
```

Shared-machine mode is a storage/deployment topology. It must not change logical authority semantics or make a Grimoire/project non-portable.

---

## 5. Crash and power-loss architecture is frozen; conformance remains work

The semantic durability contract is no longer an open architecture question.

The accepted contract is:

- successful CAS Preserve means the named immutable content is durable and verifiable after supported crash/reset/power-loss recovery;
- successful RecordRegistry finalization means all admissions in that transaction are durable and atomically visible;
- every CAS value referenced by newly authoritative records completes durable Preserve before the registry transaction may finalize;
- authority that must precede an external action, especially Waking before process spawn, finalizes durably before that action may occur;
- Grimoire + initial Root is an explicit atomic record group;
- terminal `WakingResult` + the terminal Activation fact it determines are atomic where required by execution semantics;
- ordinary porcelain composition otherwise preserves truthful partial completion;
- lack of a returned acknowledgement does not prove non-completion; recovery inspects durable identity and retries idempotently;
- CAS residue without RecordRegistry admission is valid; registered authority whose required CAS content is unavailable is an integrity/durability failure.

What remains is **implementation conformance**, not architecture design.

The chosen CAS and RecordRegistry implementations must demonstrate these guarantees with failpoints, abrupt-process tests, and a reset/power-loss-capable validation strategy appropriate to the backend.

---

## 6. Transitional M1 implementation text remains historical, not normative topology

PR #16 implemented a deliberately minimal definition-history store before the final history authority and storage seams were settled.

The following remain useful implementation evidence but must not be promoted into permanent architecture:

```text
giwri-lore::LoreStore
.giwri/lore/revisions/*.json
.giwri/lore/rituals/*.json
.giwri/lore/snapshots/*
StoreFiles
one store-wide advisory mutation lock
RegisteredRitual.head
WorkflowLineageId
DefinitionRevision / DefinitionRevisionId
BindingStatus::Bound / BindingStatus::Unbound
```

These names/layouts may remain temporarily during migration and testing. Their physical structure is not part of durable semantic identity.

**Status as of M2 slice S7:** the migration has landed. None of the names above exists in the implementation any longer, and `.giwri/lore/` is read by nothing at all — the one-way importer that once read it, `crates/giwri-lore/src/legacy_import.rs`, is deleted, by owner decision on 2026-09-09 (`agent-plans/2026-09-09-project-identity.md`). The list above is therefore history rather than a live layout.

The migration target is:

```text
history / execution / project-state domain semantics
                    |
                    v
              RecordRegistry
          RecordId -> ContentDigest
                    |
                    v
                logical CAS
                    |
                    v
          PhysicalObjectStore
```

---

## 7. Reconciliation of older open-question wording

The following older statements should be interpreted as superseded:

### `storage-and-execution-view-semantics.md`

Older `AuthorityStore` wording is replaced by the `RecordRegistry` model in [`record-registry-semantics.md`](record-registry-semantics.md). The separation is between **CAS content preservation** and **authoritative transactional admission**, not between two independent immutable byte stores.

### `persistence-schema-freeze-requirements.md` requirement 17

The statement that the definition-revision record is "not content-addressed" refers to **historical observation identity**. The canonical serialized record body is ordinary immutable CAS content. UUIDv7 remains the historical identity; `ContentDigest` remains the immutable-body identity.

### `history-authority-record-shape-sketch.md` remaining-review section

The crash/power-loss question is now closed at the semantic architecture level by [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md). Backend conformance remains a readiness/implementation gate.

### PR #16 description

Older language listing Grimoire/Bloodline/Scion authority, tether resolution, advancement storage, cross-Grimoire derivation, principal/time shapes, or crash durability as future architecture work is stale. Those questions have accepted semantic answers. Implementing the accepted model and proving backend conformance are follow-on implementation work.

---

## 8. Deliberately deferred items are not architecture blockers

The following remain intentionally deferred without reopening the history/persistence architecture:

- exact CLI spelling and command ergonomics;
- exact physical SQLite/other database schema;
- choice of V1 CAS physical representation;
- shared-machine service/database/synchronization details;
- hosted synchronization and wire protocols;
- exact Bloodline rename/alias command and record surface, until demonstrated use requires it;
- stronger principal authentication mechanisms;
- repair tooling and richer cross-replica correspondence machinery;
- physical packing/chunking/tiering optimizations.

These may add implementation or surface detail without changing the frozen semantic boundaries above.

---

## 9. Freeze status

For the architecture questions raised and developed through PR #16 review:

> **The history authority model, project binding model, immutable-storage boundary, RecordRegistry role, and crash/power-loss durability semantics are closed.**

The next phase is implementation migration and conformance:

1. move canonical immutable history record bodies into the ordinary logical CAS;
2. implement the accepted Grimoire/RitualRevision/TetherResolution/Bloodline/BloodlineAdvance/GrimoireDerivation model above a backend-neutral RecordRegistry;
3. preserve portable/local V1 operation while leaving the shared-machine seam open;
4. implement a conforming V1 RecordRegistry backend without leaking its database mechanics into domain semantics;
5. run the persistence and crash-conformance fixtures before treating the concrete durable implementation as proven.

Architecture should be reopened only if implementation evidence exposes a contradiction or an unrepresentable required workflow, not merely because the first backend has a convenient feature.