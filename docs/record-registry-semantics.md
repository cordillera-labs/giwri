# Record Registry and CAS semantics

**Status:** accepted architecture clarification as of 2026-08-27.  
**Scope:** the boundary between GIWRI's logical CAS and authoritative historical-record admission.  
**Non-goals:** choosing a permanent physical CAS backend, choosing a permanent RecordRegistry backend, defining hosted synchronization, or freezing the current M1 file-backed definition-history implementation.

This document clarifies the storage-role split described in [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) and the observation/content identity split described in [`history-identity-vocabulary.md`](history-identity-vocabulary.md).

The central rule is:

> **GIWRI has one logical universe of immutable content: the CAS. The RecordRegistry does not store a second copy of immutable record bodies; it establishes which CAS objects have authoritative historical standing under durable record identities.**

Where older architecture text says `AuthorityStore`, that role should now be read as **RecordRegistry**. The older name must not be interpreted as requiring a second immutable object store alongside the CAS.

---

## 1. All immutable record bodies live in the logical CAS

Canonical immutable values are preserved through the logical CAS and addressed by `ContentDigest` regardless of their semantic role.

This includes ordinary workflow and project values such as:

- file payloads;
- immutable directory / ProjectState trees;
- normalized Ritual values;
- exact authored definition snapshots;
- collections and GatherPopulation values;
- reports, retained evidence, and other preserved execution outputs;

and it also includes the canonical serialized bodies of immutable authority-bearing records such as:

- `RitualRevision`;
- `TetherResolution`;
- `BloodlineAdvance`;
- Grimoire and Bloodline creation observations;
- `GrimoireDerivation`;
- Wakings and Waking results;
- Runtime resolutions and their results;
- Activation resolutions and terminal-disposition facts;
- Capture, Promotion/Advance, Interment/Resurrection, Publish/effect, continuation, and other durable observation families.

The distinction between these values is semantic, not a reason to create parallel immutable byte stores.

Conceptually:

```text
                         logical CAS
                             |
        +--------------------+---------------------+
        |                                          |
 ordinary immutable values                immutable record bodies
 files / trees / Rituals /                canonical serialized
 outputs / evidence                       authority observations
        |                                          |
   ContentDigest                              ContentDigest
```

`PhysicalObjectStore` remains the implementation seam beneath the logical CAS. Loose files, packed objects, SQLite blobs, local-network storage, and later remote storage are physical choices and must not change the logical `ContentDigest` identity of the value.

---

## 2. Historical record identity remains observation identity

Storing an immutable record body in the CAS does **not** make its `ContentDigest` the identity of the historical observation.

GIWRI retains the established identity law:

> **Every independently created durable historical fact receives its own opaque UUIDv7 identity. Every canonical immutable semantic value receives a versioned content-derived identity.**

For example:

```text
RitualRevisionId R51  ---> record body digest D7
RitualRevisionId R78  ---> record body digest D9
```

R51 and R78 remain distinct authoring observations even if their record bodies happen to reference byte-identical or semantically identical Ritual content.

The observation identity answers **which historical fact is this?** The record-body digest answers **which immutable bytes encode that fact?**

The same historical identity must never admit two different immutable record bodies:

```text
A7 -> digest X
A7 -> digest X     => idempotent convergence

A7 -> digest X
A7 -> digest Y     => integrity failure
```

Content equality therefore remains correspondence, never historical identity or provenance.

---

## 3. RecordRegistry is transactional admission, not blob storage

The backend-neutral role is named **RecordRegistry**.

Its irreducible durable responsibility is conceptually:

```text
RecordId -> ContentDigest
```

with enough type information and transaction semantics to validate and atomically admit related records.

A minimal conceptual entry is:

```text
RegisteredRecord
    id: durable record / observation identity
    kind: record family
    digest: ContentDigest<canonical-record-body>
```

The RecordRegistry may maintain secondary lookup structures such as:

```text
RitualRevisions by GrimoireId
TetherResolutions by subject RitualRevisionId
BloodlineAdvances by BloodlineId
records by principal / time / continuation / GraphInstanceId
```

but these should be treated as rebuildable indexes wherever their information is already present in registered immutable record bodies.

The registry must not become a second canonical home for record bytes merely because a convenient backend can store blobs.

The same rebuildable-index doctrine sanctions storage-metadata tables that are not registry indexes at all. The rebuildable content index — `giwri.content-by-id`, the bare-hex → representation-descriptor mapping of [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) §2.5 — lives beside the registry's own tables in the one embedded metadata file for operational convenience. Physical co-residence shares nothing semantic:

- the roles own disjoint tables;
- a backend that holds one exclusive handle per open database shares that handle — open either role, then derive the other from it — rather than opening the file twice;
- no admission, authoritative lookup, or recovery-correctness decision ever reads the index, and admissions are byte-for-byte unaffected by its presence, absence, or rebuild.

Losing or rebuilding such a table changes lookup speed, not authority.

### Required semantic capabilities

A RecordRegistry implementation must support the semantic operations required by the durable model, including:

- lookup of a registered record identity and its canonical record-body digest;
- idempotent re-admission of the same identity→digest association;
- rejection of one record identity being associated with different record bodies;
- enumeration or indexed discovery sufficient to reconstruct authoritative history;
- atomic admission of the small groups of records whose semantics require one local transaction;
- durable acknowledgement under the crash/power-loss contract;
- consistent validation of local uniqueness and relationship invariants that must hold at admission time.

The history, execution, project-state, and other domain layers enforce their semantic invariants above this interface. They should not depend on SQL tables, SQLite WAL behavior, filesystem rename rules, or another backend-specific mechanism.

---

## 4. CAS presence is not authority

The CAS may contain immutable objects that never became authoritative observations.

This is deliberate.

For an authority-bearing record, the operation is:

```text
construct canonical record body
        |
        v
Preserve body in CAS
        |
        | durable CAS acknowledgement
        v
RecordRegistry admission
        |
        | durable transaction finalization
        v
authoritative recorded fact
```

The ordering law is:

> **Preserve the immutable record body before registering the authoritative identity that names it.**

Therefore a crash may validly leave:

```text
record body present in CAS
no RecordRegistry admission
```

That object is unreachable residue and does not prove that the historical fact was recorded.

The inverse state is invalid:

```text
RecordRegistry says A7 -> digest X
CAS cannot durably provide X
```

A RecordRegistry implementation must not acknowledge a transaction that references an immutable record body whose required CAS preservation has not already completed durably.

This preserves the broader GIWRI distinction:

- **Preserve** makes immutable content durably available;
- **Record** establishes authoritative historical standing.

---

## 5. Atomic multi-record authority does not require CAS transactions

GIWRI does not require one distributed transaction spanning the RecordRegistry and CAS.

Immutable bodies are preserved first. The RecordRegistry then atomically admits the related identities.

For ordinary Grimoire creation:

```text
Preserve Grimoire record body G          -> digest GD
Preserve initial RitualRevision Root R1  -> digest RD

BEGIN RecordRegistry transaction
    register G  -> GD
    register R1 -> RD
FINALIZE
```

After interruption, either neither admission is authoritative or both are authoritative. CAS residue from a failed pre-finalization attempt is harmless.

The same pattern applies to execution-side atomic record groups already required by the architecture, such as a terminal `WakingResult` together with the semantic terminal fact it determines.

**[Added 2026-09-05]** The `ReuseDecision` family joins the registry on these terms and adds no new mechanism. It reserves no observation identity of its own — the reserved-identity inventory is keyed on observation-id types, and this family has none: its `RecordId` references the `ActivationId` it was decided for. It never records alone, and its two groups are ordinary instances of the pattern above: a miss is admitted with the `Waking` it explains, and a hit with the `ActivationResolution` it produced.

Most user-facing porcelain operations remain compositions of separately finalized primitive observations. A later optional `BloodlineAdvance` must not be folded into the transaction that records a truthful `RitualRevision` or `TetherResolution` merely because one backend makes a larger transaction convenient.

---

## 6. RecordRegistry backend is replaceable

`RecordRegistry` is a semantic persistence interface, not a commitment to SQLite.

Possible implementations include:

```text
FileRecordRegistry       transitional / testing
SqliteRecordRegistry     plausible V1 implementation
SharedMachineRegistry    later machine-wide mode
future embedded or service-backed implementations
```

The architecture must make migration operate on logical registered observations rather than a backend's physical database format.

Conceptually:

```text
old RecordRegistry
    enumerate authoritative ID -> digest admissions
             |
             v
new RecordRegistry
    absorb the same admissions
```

Canonical record bodies remain in the CAS and retain their `ContentDigest`s. Durable record identities retain their UUIDv7s. Rebuildable indexes may be regenerated from the admitted record bodies.

This also provides the seam required for the accepted storage sequencing:

```text
V1: portable/local RecordRegistry + portable/local CAS closure
later: optional machine-shared RecordRegistry / replica and shared CAS facilities
```

Shared-machine deployment must not introduce a different authority model or make a project non-portable.

---

## 7. The M1 LoreStore layout was transitional — **the migration has landed**

**Status as of M2 slice S7:** the migration this section required is complete. `giwri-lore` is now a domain facade over `giwri-history`; canonical history record bodies enter the ordinary logical CAS and their identities are admitted through the `RecordRegistry`; `RegisteredRitual.head` and the store-wide mutation lock are gone; and `.giwri/lore/{revisions,rituals,snapshots}` is read by nothing at all — the one-way `giwri ritual migrate` importer that once read it is deleted, by owner decision on 2026-09-09 (`agent-plans/2026-09-09-project-identity.md`). The section below is kept because it names the reasoning, not because it describes the implementation.

PR #16's `giwri-lore::LoreStore` predated the final Grimoire/Bloodline/Scion record family and the RecordRegistry/CAS clarification.

Its physical layout contained separate UUID-addressed revision JSON files, mutable tracked-Ritual registration files, and a definition-text snapshot directory. That implementation was useful for proving M1 identity, convergence, compare-and-set, validation, and audit semantics, but it was **not** the permanent storage architecture.

In particular, the following must not be carried forward as architectural requirements:

```text
UUID-addressed immutable record files as a second record-body store
LoreStore-specific snapshot storage as a separate CAS
one store-wide filesystem mutation lock as the universal transaction mechanism
RegisteredRitual.head as the final maintained-selection model
```

During the history-model implementation migration:

- canonical immutable history record bodies should enter the ordinary logical CAS;
- durable history identities should be admitted through the RecordRegistry;
- Grimoire/Bloodline/Scion semantics should live in the history-domain layer above those storage seams;
- the current file-backed implementation may remain temporarily as migration/test support, but its layout must not leak into durable semantic identity.

The name `LoreStore` is likewise transitional implementation vocabulary and should not name the backend-neutral storage abstraction.

---

## 8. Architecture summary

The intended dependency structure is:

```text
             domain semantics
   history / execution / project state
                    |
                    v
             RecordRegistry
      transactional authoritative admission
             RecordId -> digest
                    |
                    v
               logical CAS
          all immutable content
                    |
                    v
          PhysicalObjectStore
     loose / packed / local / remote
```

Other semantic values that do not require historical admission use the same logical CAS without going through the RecordRegistry.

The stopping rule is:

> **Do not create another immutable storage model merely because a value also carries historical authority. Preserve its bytes in the CAS; use the RecordRegistry only to establish authoritative identity and transactional visibility.**

This clarification should guide the remaining crash/power-loss durability freeze and the M1 history-store migration.
