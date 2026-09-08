# Plan: M2 S4 RecordRegistry adapter-capability matrix and backend selection

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Select the first durable `RecordRegistry` backend for GIWRI M2 by evaluating candidate embedded stores against the explicit backend-guarantee list in `docs/storage-and-execution-view-semantics.md` §2.4 and the finalization guarantee in `docs/crash-and-power-loss-durability-contract.md` §3–§4. The decision binds one adapter module, never the domain contract: `RecordRegistry` stays backend-neutral and the same conformance suite runs against every adapter.
**Consumes:** `giwri-store` S1 substrate (`ContentStore`, `Preserved`, `DurabilityObserver`), `giwri-domain` S3 record identity (`RecordId`, `RecordKind`).
**Unblocks:** S5 recovery orchestration, history-model migration off the transitional `giwri-lore` file layout.
**Does not implement:** domain record families or bodies, recovery orchestration, cross-replica absorption, history migration, CLI surface.

---

## 1. What the registry role actually requires

`docs/record-registry-semantics.md` §3 fixes the irreducible durable responsibility as
`RecordId -> ContentDigest<canonical-record-body>` plus enough transaction semantics to admit
related records atomically. `docs/storage-and-execution-view-semantics.md` §2.4 closes with the
sentence that drives this whole evaluation:

> A backend suitable for immutable physical objects is not automatically suitable for
> transactional RecordRegistry admission.

So the candidate set is not "storage engines" but "engines that can make a small set of key
associations durable and atomically visible in one step, and tell the truth about when that step
completed". The properties below are §2.4's list, read in the registry role rather than the
physical-object role.

| §2.4 property | What it means for the registry role |
| --- | --- |
| atomic create-if-absent | admitting an unused `RecordId` must not race with another admitter |
| no-overwrite | an admitted `RecordId -> digest` is never silently replaced |
| read-after-successful-write | a finalized admission is visible to the next lookup |
| durability after acknowledgement | finalization returns only after its durability barrier completed |
| concurrent-writer safety | independent transactions never corrupt each other |
| integrity verification | the backend detects its own structural corruption |
| streaming | irrelevant here: admissions are two short identities, not payloads |
| practical object-size limits | irrelevant here for the same reason |
| locality and transport | V1 is a portable per-project local store |
| consistency model | a lookup must not observe a partially applied group |
| reclamation / delete support | needed for index rebuild and later administrative maintenance |
| atomic transactions for authority groups | the load-bearing requirement (§5 of the registry doc) |
| idempotent admission by stable record identity | the identity law of §2 of the registry doc |

## 2. Candidate matrix

Four candidates were considered. `Y` means the backend provides the property directly; `Y*` means
it is provided but with a caveat named in the notes; `N` means it is not provided.

| Property (registry role) | redb 4 | SQLite via `rusqlite` (bundled) | `sled` | File-per-admission + directory barriers |
| --- | --- | --- | --- | --- |
| atomic create-if-absent | Y | Y | Y | Y |
| no-overwrite | Y (enforced above the backend) | Y (enforced above the backend) | Y (enforced above the backend) | Y (hard link) |
| read-after-successful-write | Y | Y | Y | Y |
| durability after acknowledgement | Y | Y* | Y* | Y |
| concurrent-writer safety | Y* | Y | Y | Y |
| self integrity verification | Y | Y | Y | N |
| consistency model | MVCC snapshot reads | WAL/rollback journal | lock-free log | none |
| reclamation / delete | Y | Y | Y | Y |
| **atomic multi-record group** | **Y** | **Y** | **Y\*** | **N** |
| idempotent admission by identity | Y | Y | Y | Y |
| pure Rust, no C toolchain | Y | N | Y | Y |
| single-file, portable per project | Y | Y | N (directory) | N (directory) |
| maintenance status | active | active | effectively unmaintained | ours to maintain |
| `unsafe_code = "forbid"` in *our* code | Y | Y | Y | Y |

Notes on the caveats:

- **redb, concurrent-writer safety.** redb serializes write transactions: one writer at a time,
  concurrent readers unaffected (MVCC). That is safe, not parallel. It is acceptable because the
  adapter never holds the writer across caller work — see §4 — and because GIWRI's parallelism
  requirement is that the *domain contract* impose no store-wide lock, not that one embedded file
  admit records from eight threads at once. A later shared-machine or replica topology replaces
  the adapter, not the contract.
- **SQLite, durability after acknowledgement.** Truthful only under `synchronous = FULL`. The
  common `WAL` + `synchronous = NORMAL` pairing acknowledges before the barrier and would quietly
  break §3 of the durability contract. Getting this right means the adapter carries a pragma
  policy that a future maintainer can silently weaken for throughput.
- **sled, atomic multi-record group.** Batches are atomic, but sled's own documentation has long
  described its recovery story as in flux, and the crate has had no substantive release in years.
  An unmaintained durability layer is the wrong foundation for a persistence freeze.
- **File-per-admission.** Rejected on the row that matters: there is no honest way to make two
  admissions atomically visible with directory operations alone without building a write-ahead log
  by hand. `docs/record-registry-semantics.md` §7 explicitly names the M1 file layout as
  transitional and warns against carrying "one store-wide filesystem mutation lock as the universal
  transaction mechanism" forward.

## 3. Decision

**redb 4 is the first durable `RecordRegistry` adapter.** The deciding reasons, in order:

1. **Atomic group admission is a primitive, not a construction.** A redb write transaction makes
   every insertion in it visible together or not at all, which is exactly the shape §5 of the
   registry doc and §7 of the durability contract require. Nothing has to be invented.
2. **The durability barrier is where the contract needs it.** redb's default durability level
   returns from transaction finalization only once the change is persistent, so
   `RecordTransaction::finalize` can honestly claim §3's acknowledgement guarantee with one
   configuration decision rather than a pragma policy that can drift.
3. **Pure Rust, no C toolchain.** The workspace forbids `unsafe` in its own code and the repository
   gate runs everywhere contributors do; adding a bundled C library to the build for a table of two
   short strings is cost without a matching benefit.
4. **Single-file and portable.** V1 storage sequencing (registry doc §6) is a portable per-project
   closure. One file beneath the engine-private root moves with the project.
5. **Migration cost is bounded by design.** Registry doc §6 requires migration to operate on
   logical admissions, not a physical database format. The adapter exposes exactly
   `enumerate`, so absorbing this registry into a different one is a loop over registered
   observations.

**Documented fallback: SQLite via `rusqlite` with the bundled feature.** If redb's maturity, its
single-writer serialization, or its on-disk format version policy ever becomes the binding
constraint, SQLite is the replacement: it satisfies every row above, it is the most heavily
validated durable transaction implementation available, and `docs/record-registry-semantics.md` §6
already names `SqliteRecordRegistry` as a plausible V1 implementation. Switching means writing a
second adapter module and running the same `run_record_registry_conformance` suite against it. It
means changing nothing above the trait.

## 4. What the decision must not leak

The whole point of the matrix is that this choice is confined to one module. Concretely, the
adapter is written so that:

- no type from redb appears in `record_registry.rs`, `memory_registry.rs`, or
  `registry_conformance.rs`, and none appears in any public signature of the crate;
- redb failures are translated at the module boundary into the crate's own located rejections, so
  callers see one integrity taxonomy regardless of backend;
- the adapter never holds a backend write transaction open across caller work. `begin` stages
  admissions in memory; the backend write transaction is opened, filled, and finalized inside
  `finalize`. A caller that is slow between two `admit` calls therefore blocks no other writer, and
  a caller that abandons a transaction has taken nothing that needs releasing;
- the only identifier in GIWRI-authored code that spells the banned VCS persistence verb is the
  third-party method call itself, which `scripts/architecture-check.sh` exempts by shape.

## 5. Implementation checklist

1. **Tests first (red).**
   - [x] Registry conformance suite written against the not-yet-existing trait and both adapters.
   - [x] Preserve-before-Record: admission with a real `Preserved` succeeds; the durable adapter's
         defensive existence check rejects a digest with no preserved body, reached through a
         crate-internal escape hatch that forges the token.
   - [x] Index-rebuild equivalence: the kind index is discarded and rebuilt from enumeration.
2. **Backend-neutral surface.**
   - [x] `record_registry.rs`: `RegisteredRecord`, `RegistryProperty`, `RegistryCapabilities`,
         `RecordRegistry`, `RecordTransaction`, `Finalized`, `RecordBodies`.
   - [x] `memory_registry.rs`: the adapter that claims no durability.
3. **Durability boundaries.**
   - [x] `RegistryFailPoint` added to `durability.rs` beside the intact CAS `FailPoint` set.
   - [x] `RecordingDurability` records both sequences in one interleaved order.
4. **Durable adapter.**
   - [x] `durable_registry.rs` over redb, with every registry failpoint wired.
   - [x] Atomic two-record group proven all-or-nothing across abandonment and across reopen.
5. **Validation.**
   - [x] Architecture checks, formatting, pedantic Clippy, workspace tests, coverage gate.
