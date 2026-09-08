# Plan: M2 slice S1 — logical CAS, physical object-store seam, durability primitives

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Establish the bottom seam of the frozen storage architecture in a new
`giwri-store` crate: a logical content-addressed store whose Preserve is durable
on acknowledgement, over a deliberately narrow physical object-adapter contract,
plus the durability-observation hook every later failpoint test depends on.

**Consumes:** `giwri-domain` identities (`ContentDigest`, `DigestDomain`,
`StorageObjectId`, `EnginePrivateRoot`).

**Unblocks:** S2 record registry (`RecordId -> ContentDigest` admission), trees,
recovery orchestration, reclamation.

**Does not implement:** RecordRegistry, `RecordId`, trees, domain record bodies,
history migration, execution, CLI surface, recovery orchestration, reachability
or retention references, chunking/packing/compression/streaming, reclamation
beyond the `remove` trait seam.

## Implementation checklist

### 1. Tests first

- [x] Parameterized `PhysicalObjectStore` conformance suite written against
      adapters that do not yet exist: identity round trip, absent-object
      behaviour, identical convergence, different-bytes refusal, concurrent
      identical writers, durable reopen, removal — each gated on the
      capabilities its adapter claims.
- [x] `ContentStore` unit tests: preserve/load round trip per digest domain,
      corrupted bytes yield a typed integrity failure, `contains` does not imply
      durability, domain separation.
- [x] Durability-observer tests: every failpoint reached in documented order per
      preserve; `Continue::Abort` at each point leaves either "value absent" or
      "value present and verifying" for a fresh `ContentStore`.

### 2. Implementation

- [x] `store_error` — located typed errors, one per invariant, shared by
      ordinary reads and later verification.
- [x] `durability` — failpoints, observer, observation handle, barrier
      primitives.
- [x] `object_store` — trait, `PutOutcome`, `ObjectStat`, capability descriptor.
- [x] `memory_objects` — reference in-memory adapter.
- [x] `local_objects` — filesystem adapter beneath the engine-private root,
      including complete enumeration that propagates entry-level failures.
- [x] `content` — logical CAS, `Preserved` proof token, physical naming.
- [x] `conformance` — shared capability-gated adapter conformance suite.

### 3. Validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`,
      `cargo fmt --all --check`, pedantic Clippy with warnings denied,
      `cargo test --workspace`, `scripts/coverage.sh`.
