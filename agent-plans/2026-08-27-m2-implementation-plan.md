# Plan: Milestone 2 — conforming persistence substrate and safe local shell execution

**Date:** 2026-08-27
**Status:** Complete — all eighteen slices landed on `feat/m2-integration`; item 5.7 is deferred with an entry in `DEFERRED.md`, and §13's documentation corrections landed in the closing reconciliation slice.
**Scope:** Translate the frozen storage, durability, history, dataflow, and execution semantics into a dependency-ordered implementation sequence. M2 builds the *minimum conforming persistence substrate required for safe execution* — logical CAS, physical object-store adapter, backend-neutral `RecordRegistry`, Preserve-before-Record durability conformance — and then the execution layer that sits on it: materialization, execution-view binding enforcement, kernel-isolated Wakings, terminal harvesting, immutable Activation dataflow, and the Capture boundary. It also migrates the transitional M1 history implementation onto that substrate so GIWRI ends M2 with exactly one persistence architecture.
**Consumes:** frozen semantics on `main` at `af99149d1f0ed047fe43c08d8c03e13f3285b3ac` (post-PR-#19 reconciliation) — principally `docs/storage-and-execution-view-semantics.md` §16, `docs/record-registry-semantics.md`, `docs/crash-and-power-loss-durability-contract.md`, `docs/control-execution-semantics.md`, `docs/state-transition-and-dataflow-semantics.md`, `docs/effect-ambiguity-and-retry-semantics.md`, `docs/history-authority-record-shape-sketch.md`, `docs/authored-surface-schema.md`.
**Unblocks:** M3 exact reuse, richer provenance/event history, storage telemetry, reclamation; M4 mapped expansion/gather runtime.
**Does not implement:** exact reuse beyond reserving its interfaces; mapped runtime expansion/gather; general recurrence/revenance; remote execution; shared-machine synchronization; remote CAS/tiering; Archive/Hydrate/Embalm/Exhume; advanced reclamation; Bell Tower; Vigils/manual gates; the fault engine; a GUI; rich private Git-repository emulation; lifecycle hooks; merge/force Publish; Necropolis concepts or node roles.

---

## 1. Current-state audit

### 1.1 Repository head

`main` is at `af99149d1f0ed047fe43c08d8c03e13f3285b3ac` ("Merge pull request #19 from cordillera-labs/docs/post-16-cleanup"), verified with `git rev-parse HEAD`. Working tree is clean apart from the untracked coordination plan `agent-plans/2026-08-27-m2-overnight-run-coordination.md`. 24,952 lines of Rust across seven crates.

### 1.2 Crate dependency graph as it stands

```text
giwri-domain       (no giwri deps; blake3, serde, uuid)
giwri-protocol   (serde only — independent island)
giwri-definition (-> giwri-domain; toml, unicode-normalization)
giwri-lore       (-> giwri-domain, giwri-definition; tempfile dev-dep)
giwri-cli        (-> giwri-domain, giwri-definition, giwri-lore, giwri-protocol; clap, serde, serde_json)
giwri-engine       (no deps — empty)
giwri-fault      (no deps — empty)
```

### 1.3 Existing code that M2 reuses unchanged

**`giwri-domain` — the identity layer is done and should not be re-derived.**

- `ContentDigest` with `DigestDomain` (10 variants: `FileContent`, `Tree`, `DefinitionText`, `NormalizedDefinition`, `NormalizedFaultOverlay`, `NormalizedRunMetadata`, `ElaboratedGraph`, `EffectiveConfiguration`, `CollectionValue`, `GatherPopulation`), `DigestAlgorithm::Blake3`, BLAKE3 keyed derivation per domain (`giwri:v1:<domain>`), canonical `<domain>:<algo>:<64-hex>` string form, custom serde through that string, `verifies(&[u8])`. This is the single hashing entry point in the workspace.
- `TreeRecord` / `TreeEntry` / `TreeEntryKind{File, ExecutableFile, Symlink, Directory}` — the frozen v1 Merkle record with bytewise-sorted entries, `encode()` producing exact canonical bytes (`{"entries":[{"child":..,"kind":..,"name":..}],"schema":1}`), `digest()`, `lookup()` (binary search), and `resolve(segments, &mut dyn FnMut(&ContentDigest) -> Option<&TreeRecord>)` — a storage-agnostic subtree-loader seam that is exactly the shape the CAS needs.
- Sixteen UUIDv7 observation identities including `GraphInstanceId`, `ExecutionContinuationId`, `ActivationId`, `WakingId`, `ExecutorInstanceId`, `CaptureObservationId`, `PublishAttemptId`, `ExpansionInstanceId`, `MappedOccurrenceId`, all with `generate()`/`from_uuid()` (v7-validated)/`as_uuid()`.
- `LogicalPath` (portable, relative, no traversal/backslash/drive prefix), `AuthorityClass{Delegable, EngineReserved}`, `ReservedNamespace{Cas, Admin, Provenance, DefinitionHistory, Retention, Reclamation}`, `AuthorityTarget`, `WorkflowBinding`, `EnginePrivateRoot::giwri_state()` (root `.giwri`), `ErrorCode`.

**`giwri-definition` — the authored surface and its identities are done.**

- Three-stage pipeline: `RitualDocument::parse` (strictly local, located errors) → `ValidatedRitual::validate` (reference resolution, derived edge set, entry/reachability rules, cycle rejection, path-scope composition) → two independent identity tracks: `DocumentIdentity` (definition-text, normalized-ritual, normalized-fault-overlay, normalized-run-metadata) and `elaborated_graph_digest` (defaults explicitly filled).
- `Summon { command: Vec<String>, reuse: Option<ReusePolicy>, runtime: Option<Runtime>, inputs, bindings, slots, policy, after }`; `ReusePolicy{Never(default), Exact}`; `Runtime { capabilities: Vec<String>, timeout: Option<String> }`; `BindingKind{Read, Edit, Create, Scratch, Effect}`; `AccessMode{Read}`; `SlotKind{File, Tree, Collection}`; `Disposition{Resolved, ExecutionFailed, ContractFailed, InputConflicted, Abandoned, Skipped}`; `OutputPolicy`; `InputSource{Resolution, Evidence}`.
- `CanonicalJson` — the single RFC 8785 (JCS) encoder in the workspace. `ViewPath`, `CapturePattern`, `ENGINE_RESERVED_CAPTURE_SEGMENTS`, `path_overlap::{containment, refines, capture_containment}` — the path-scope algebra M2's execution views need.
- `SCHEMA_VERSION = "0.0.1"` (`document.rs:25`), accepted by equality; append-only private `SCHEMA_TABLE` mapping each authored `giwri_schema` to `DomainSchemas { ritual, fault_overlay, project }`; `CURRENT_SCHEMAS` = newest row; `CANONICAL_RECORD_SCHEMA: i32 = 1` carried *inside* digested bytes.

**`giwri-protocol`** — `PROTOCOL_VERSION`, `MachineEnvelope<T>`, `MachineErrorEnvelope`, `MachineWarning`. Reusable for the execution surface as-is.

**`giwri-cli`** — `validate`, `inspect`, `why {edge, summon, skipped-if}`, `ritual {track, status, record, snapshot, import, verify}`, global `--json` and `--project`. Dispatch lives in `execute.rs`. Output is pretty JSON envelopes on stdout (no NDJSON yet).

### 1.4 Transitional code that must be replaced or wrapped

**`giwri-lore` (5,768 lines, 126 inline tests, no `tests/` directory).**

- `LoreStore` (`lore_store.rs`, 2,967 lines) with `track` / `status` / `record_revision` / `snapshot_unbound` / `import` / `absorb_revision` / `revision(s)` / `snapshot` / `registered_ritual(s)` / `audit`.
- `StoreFiles` (`store_files.rs`, crate-private) is the only module touching `std::fs`. On-disk layout: `.giwri/lore/revisions/<uuid>.json`, `.giwri/lore/rituals/<uuid>.json`, `.giwri/lore/snapshots/<64-hex>`, `.giwri/lore/pending/<pid>-<counter>.pending`, `.giwri/lore/mutation.lock`.
- Mutable state: `RegisteredRitual.head: DefinitionRevisionId`, moved by compare-and-set under one store-wide advisory `File::lock()` held across the whole read-check-write sequence (this is why `rust-version = "1.89"` is pinned).
- **`StoreFiles::write` is write-to-pending + `fs::rename` with no `fsync` anywhere — not on the file before rename, not on the parent directory after.** The M1 store therefore does *not* satisfy the frozen Preserve/Record durability contract; it satisfies only rename-atomicity of a single file. This is the single most load-bearing gap.
- `record_json.rs` — a hand-rolled reader/writer over `giwri_definition::CanonicalJson` for a closed flat object-of-strings shape. Reusable pattern; the shape is too narrow for the accepted record family (which needs nested authority context).
- `audit()` is a correct exhaustive orchestrator that shares every primitive with ordinary reads (`revision()`, `snapshot()`, `registration_of_entry()`, `verify_recorded_identity`). **This DRY-verification property is the behavioural contract the migration must preserve**, per `docs/storage-validation-and-verification.md`.

**`giwri-engine` is 5 lines of doc comment with no public items.** Plan the executor from zero.

**`giwri-fault` is a 3-line stub.** Untouched by M2.

### 1.5 Semantic requirements with no implementation at all

- Logical CAS, `PhysicalObjectStore`, `RecordRegistry`, `RecordId`, `RecordKind`, canonical record bodies as CAS values. A whole-workspace grep for `RecordId`, `trait *Store`, `trait *Cas` returns nothing. `ReservedNamespace::Cas` is an authority tag with no associated type. There is no partial abstraction to refactor.
- Durability barriers, failpoints, recovery, integrity fail-closed behaviour.
- `ObservationTimestamp` / `ObservationDuration` / clock quality; `AuthorityContext` (principal, invocation, executor, message); `PrincipalRef`, `PrincipalUse`, `InvocationCause`.
- The accepted history family: `Grimoire`, `RitualRevision`, `TetherResolution`, `Bloodline`, `BloodlineAdvance`, `GrimoireDerivation`. None exist; the crate carries `DefinitionRevisionRecord`, `WorkflowLineageId`, `BindingStatus{Bound,Unbound}`, `RegisteredRitual.head` instead.
- `ambiguous_retry` — **zero occurrences in any `.rs` file.** It exists only in documentation.
- Capture (filesystem walk → canonical tree), materialization, execution views, sandbox, Waking lifecycle, `ResolvedInputSet`, input-conflict facts, `WakingResult`, `ActivationResolution`, terminal harvesting, Publish.
- `giwri.toml` has no `grimoire` / `default_bloodline` project binding fields.

### 1.6 Repository contradictions and drift

**D1 — `docs/roadmap.md` M2/M3 CAS split is stale and internally inconsistent.** M2 demands "freeze/import source state as immutable trees", "transactional result record", and "interruption recovery"; M3 then says "Add local CAS and Merkle-style directory/state trees". The first is impossible without the second. `docs/storage-and-execution-view-semantics.md` §16 and `DEFERRED.md` ("RecordRegistry and CAS durability conformance … belongs to Milestone 2") are the newer normative sequencing and win. See §2 and §13.

**D2 — `scripts/architecture-check.sh` bans the six-letter VCS persistence verb, case-insensitively, across `crates/**/*.rs`.** Every candidate embedded transactional backend spells transaction finalization with exactly that verb in its public API (`redb::WriteTransaction::…`, `rusqlite::Transaction::…`, the SQL keyword itself). The check already carries two deliberate exclusions (`pre-<verb>`, the git-interop document), so the rule is about GIWRI *vocabulary*, not about third-party identifiers — but the collision is real and blocks the registry adapter slice until resolved. This is a tooling decision, not an architecture contradiction. Resolved in slice **S0**.

**D3 — `unsafe_code = "forbid"` (workspace root `Cargo.toml`) versus the sandbox draft.** `docs/execution-sandbox-isolation.md` proposes `clone(2)` with namespace flags and a fork/exec window for mount setup. `nix::unistd::fork` and `std::os::unix::process::CommandExt::pre_exec` are both `unsafe`. This is an implementation decision with a clean resolution (§10), not an architecture reopening.

**D4 — the coverage gate measures `--lib` only.** `scripts/coverage.sh` runs `cargo llvm-cov --workspace --all-features --lib --fail-under-lines 100 --fail-under-functions 100 --fail-under-regions 99`. Integration tests under `tests/` contribute nothing. Process-death conformance is inherently a subprocess concern, so crash evidence lives outside the gate while the code it exercises must still be 100% covered by in-process unit tests. This shapes the whole test strategy (§11) and is not negotiable downward.

**D5 — `docs/effect-ambiguity-and-retry-semantics.md` §3 cannot be mechanically evaluated against the current authored surface.** The frozen default derives from "one or more declared external effects/capabilities", but `Runtime.capabilities` is an open, unvalidated `Vec<String>` normalized as a canonical set. GIWRI cannot decide whether `capabilities = ["gpu"]` grants external-effect authority. This is the one place where implementation forces a surface decision. It is resolvable *additively within the frozen semantics* by closing the V1 capability vocabulary, and does not require reopening the effect-ambiguity freeze. Resolved in slice **S8**; see §9.3.

**D6 — minor documentation drift.** `docs/technical-spec.md` shows `.giwri/{store,runs,provenance,retention,admin}` while `giwri-lore` actually writes `.giwri/lore/{revisions,rituals,snapshots}`. `docs/definition-revision-store.md` describes the transitional store as current. `docs/git-interoperability-and-lifecycle-hooks.md` remains exploratory and subordinate. See §13.

**D7 — a latent correctness gap in existing code.** `TreeRecord::resolve` walks a digest-addressed graph through an injected loader with no visited-set or depth guard. A malformed or hostile tree closure with a digest cycle loops indefinitely. Under content addressing a true cycle requires a digest collision or a forged record, so this is a fail-closed hardening item, not a live bug — but it becomes reachable the moment a real CAS supplies the loader. Fixed in **S2**.

**No genuine architecture contradiction was found.** D5 is the closest, and it is a surface gap inside a frozen semantic, not a contradiction between two frozen semantics.

---

## 2. Proposed M2 boundary after reconciliation

### 2.1 Newly moved into M2 (from the roadmap's stale M3 wording)

Justified by `docs/storage-and-execution-view-semantics.md` §16 (the frozen V1 correctness path), `docs/record-registry-semantics.md` §7, `docs/crash-and-power-loss-durability-contract.md` §10, and the `DEFERRED.md` entry "RecordRegistry and CAS durability conformance (2026-08-27) … belongs to Milestone 2":

- storage-system-agnostic **logical CAS** abstraction;
- first **`PhysicalObjectStore`** adapter (local loose objects);
- Merkle-style directory/state trees *stored and retrieved* (the identity types already exist in `giwri-domain`);
- backend-neutral **`RecordRegistry`** abstraction and first portable/local adapter;
- **Preserve-before-Record** ordering, atomic record groups, and registry-transaction conformance;
- **durability conformance**: failpoint matrix, restart verification, recovery classification, power-loss validation strategy;
- **history-store migration** onto the CAS + `RecordRegistry` substrate (so M2 does not end with two persistence stacks alive);
- **standalone Capture**.

### 2.2 Remains M3

- **exact reuse** (`reuse = "exact"` substitution, compatibility evaluation, substitution provenance). M2 only reserves the seam: the reuse-planning step exists in the Activation pipeline and always misses.
- rich typed provenance / deterministic event log beyond the authoritative records M2 needs;
- storage telemetry (logical vs physical bytes, dedup ratio, hashing cost);
- `giwri reclaim plan`, cache eviction, unreachable-object collection;
- idempotent cross-replica import/merge beyond what the history migration itself requires;
- backend-neutral benchmarking harness (`docs/storage-and-execution-view-semantics.md` §3);
- **merge and force Publish** (they require a three-way merge and preservation-first displacement machinery that nothing in M2 execution needs).

### 2.3 Boundary decision requiring coordinator confirmation

**Safe (create-only) Publish is proposed *inside* M2; merge and force Publish move to M3.** Rationale: without any egress, M2 produces immutable results a user cannot consume, which makes the milestone unreviewable in practice. Safe Publish needs no merge algorithm and no displacement recovery — it creates destination paths that do not exist and refuses collisions without mutating anything (`docs/state-transition-and-dataflow-semantics.md` §13.1). It exercises the Capture↔Publish asymmetry and the effect-attempt record shape without pulling §13.2–13.3 forward. If the coordinator prefers a strictly minimal M2, drop slice **S17** and defer all Publish to M3.

**Coordinator decision (2026-08-27): confirmed — S17 stays inside M2.** The frozen V1 correctness path ends at the preservation-first Publish boundary; create-only Publish satisfies preservation-first trivially and gives M2 a consumable egress. Merge and force Publish remain M3.

### 2.4 Explicitly outside M2

Everything in the plan header's **Does not implement** line, plus: writable globs, content-defined chunking, delta packing, lazy/FUSE materialization, remote/LAN object stores, shared-machine mode, Interment/Resurrection, retention claims, envelope predicates, OR-join / alternative-entry convergence, definition bundling/imports, operation-message surface beyond the existing transitional `--note`.

---

## 3. Dependency-ordered implementation slices

Seventeen slices. Each is intended to be one reviewable stacked PR.

**Dispatch legend.** *Tier* is the recommended implementor model. *Wave* is the earliest wave the slice can start. Slices in the same wave with disjoint file sets may run concurrently in separate worktrees; slices listed as *serialize* must land before their dependents start because the dependents build directly on the interface they introduce.

| Slice | Objective | Tier | Wave | Prereqs | Concurrent with |
|---|---|---|---|---|---|
| S0 | Gate prep: resolve the banned-verb collision, workspace deps, test-support conventions | sonnet | 1 | — | S1, S3, S8, S11 |
| S1 | Logical CAS + `PhysicalObjectStore` + local adapter + durability primitives | **opus** | 1 | — | S0, S3, S8, S11 |
| S2 | Merkle tree layer over the CAS (preserve/load/resolve, cycle guard) | sonnet | 2 | S1 | S4 |
| S3 | `RecordId`/`RecordKind`, observation timing, `AuthorityContext` in `giwri-domain` | **opus** | 1 | — | S0, S1, S8, S11 |
| S4 | `RecordRegistry` trait, first durable adapter, transactional groups, Preserve-before-Record | **opus** | 2 | S0, S1, S3 | S2 |
| S5 | Durability/crash conformance harness, failpoint matrix, recovery verifier | **opus** | 3 | S1, S4 | S6, S10, S14 |
| S6 | History domain model above CAS + registry (Grimoire/RitualRevision/Tether/Bloodline/Advance/Derivation) | **opus** | 3 | S3, S4 | S5, S10, S14 |
| S7 | `giwri-lore` migration; retire the transitional layout; project binding fields | **opus** | 4 | S6 | S9, S13 |
| S8 | Authored surface: `ambiguous_retry`, closed capability vocabulary, `giwri_schema` 0.1.0 | **opus** | 1 | — | S0, S1, S3, S11 |
| S9 | Standalone Capture: canonical walk, exclusions, Capture record | **opus** | 4 | S2, S3, S4 | S7, S13 |
| S10 | Materialization: cache, reflink/copy, execution-view assembly from the binding algebra | **opus** | 3 | S2 | S5, S6, S14 |
| S11 | Sandbox mechanism spike (bounded, pass/fail criteria) | **opus** | 1 | — | S0, S1, S3, S8 |
| S12 | `giwri-sandbox`: kernel-enforced isolation + re-exec helper | **opus** | 4 | S10, S11 | S7, S9 |
| S13 | Waking lifecycle and executor | **opus** | 5 | S4, S8, S10, S12 | S14 |
| S14 | Immutable Activation dataflow: `ResolvedInputSet`, coherence algebra, `input_conflicted` | **opus** | 3 | S2, S4 | S5, S6, S10 |
| S15 | Recovery: startup verification, ambiguous classification, effective `ambiguous_retry` | **opus** | 6 | S5, S13, S14 | S16 |
| S16 | CLI/protocol: `awaken`, `capture`, NDJSON, `--why` over execution facts | sonnet (16a) / **opus** (16b) | 6 | S9, S13 | S15 |
| S17 | Safe (create-only) Publish boundary — *pending §2.3 confirmation* | **opus** | 6 | S9 | S15, S16 |

**Serialization spine (must not be parallelized):** S1 → S4 → S13 → S15. Everything else hangs off it.

---

### S0 — Repository gate preparation

**Objective.** Remove the two mechanical obstacles that would otherwise block S4 and every later slice, without touching semantics.

**Files.** `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`, root `Cargo.toml`, `docs/engineering-rules.md` (a short paragraph only — this is the one documentation edit inside M2 implementation, because the rule change is the documented rule).

**Interfaces introduced.** None.

**Semantic invariants enforced.** The banned-verb rule continues to reject GIWRI *vocabulary* uses. It must not become a blanket exemption. The narrow rule is: a line is exempt only when the verb appears as a third-party API identifier or SQL keyword — recognizable mechanically as `\.<verb>\(` or an uppercase SQL keyword inside a string literal — and the exemption must be accompanied by a forbidden-fixture in `architecture-check.test.sh` proving the rule still rejects `// preserve the record and <verb> it`.

**Tests.** Valid fixture (a third-party finalize call) and forbidden fixture (GIWRI prose using the verb) in `architecture-check.test.sh`, asserting the exact diagnosis text, not merely the exit code.

**Migration concerns.** None.

**Deliberately unfinished.** No backend is chosen here; the rule is written generically so S4 may pick either candidate.

- [x] 0.1 Write the forbidden fixture: `architecture-check.test.sh` case asserting that GIWRI prose using the banned verb still fails with the exact `deprecated VCS-derived persistence terminology` diagnosis.
- [x] 0.2 Write the valid fixture: a third-party finalize-call line that must pass.
- [x] 0.3 Implement the narrow exemption in `architecture-check.sh` (mechanical recognition only; no path-based blanket exclusion for `crates/`).
- [x] 0.4 Add `tempfile = "3"` to `[workspace.dependencies]` and repoint `giwri-lore`'s dev-dependency at it.
- [x] 0.5 Record in `docs/engineering-rules.md` why the exemption exists and what it deliberately does not cover.
- [x] 0.6 Run the full validation gate: `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `scripts/coverage.sh`.

---

### S1 — Logical CAS, `PhysicalObjectStore`, local adapter, durability primitives  ← **recommended first PR (see §14)**

**Objective.** Establish the bottom seam of the entire architecture: a logical CAS whose `Preserve` is durable on acknowledgement, over a deliberately narrow physical adapter contract, with the durability-observation hook every later failpoint test depends on.

**Crates/modules/files.** New crate `crates/giwri-store` (workspace member, depends on `giwri-domain` only — deliberately **not** on `giwri-definition`, so the substrate stays domain-neutral). Modules: `object_store` (trait + capability descriptor), `local_objects` (filesystem adapter), `content` (logical CAS), `durability` (barrier primitives + observer), `store_error`.

**Public interfaces introduced.**

```rust
pub trait PhysicalObjectStore {
    fn put_if_absent(&self, id: &StorageObjectId, bytes: &[u8]) -> Result<PutOutcome>;
    fn get(&self, id: &StorageObjectId) -> Result<Option<Vec<u8>>>;
    fn contains(&self, id: &StorageObjectId) -> Result<bool>;
    fn stat(&self, id: &StorageObjectId) -> Result<Option<ObjectStat>>;
    fn remove(&self, id: &StorageObjectId) -> Result<bool>;   // administrative authority only
    fn capabilities(&self) -> ObjectStoreCapabilities;
}
pub enum PutOutcome { Stored, AlreadyPresent }

pub struct ContentStore<P: PhysicalObjectStore> { /* … */ }
impl<P: PhysicalObjectStore> ContentStore<P> {
    pub fn preserve(&self, domain: DigestDomain, bytes: &[u8]) -> Result<Preserved>;
    pub fn load(&self, digest: &ContentDigest) -> Result<Vec<u8>>;   // verifies before returning
    pub fn contains(&self, digest: &ContentDigest) -> Result<bool>;
}

/// Unforgeable proof that Preserve completed durably for this digest.
/// Constructible only inside this module by a successful `preserve`.
#[derive(Clone, Copy)] pub struct Preserved(ContentDigest);
impl Preserved { pub fn digest(&self) -> ContentDigest; }
```

`Preserved` is the mechanism that turns Preserve-before-Record from a convention into a type-level invariant: S4's registry transaction will accept only `Preserved` for newly referenced values, so no caller can name un-preserved content in an authoritative record.

`ObjectStoreCapabilities` makes `docs/storage-and-execution-view-semantics.md` §2.4 executable: `{ atomic_create_if_absent, no_overwrite, read_after_write, durable_after_ack, concurrent_writer_safe, verifies_integrity, streaming, max_object_bytes, supports_remove }`. The conformance suite reads it and skips only the cases the adapter does not claim — an adapter that claims a property and fails its case is a hard failure.

`DurabilityObserver` is an always-compiled trait (not feature-gated — a feature that CI always enables is not honest) with a no-op default implementation, called at each named `FailPoint` boundary:

```rust
pub enum FailPoint {
    BeforePhysicalWrite, MidPhysicalWrite, BeforeLogicalInstall, AfterLogicalInstall,
    BeforeDurabilityBarrier, AfterDurabilityBarrier, BeforeAcknowledgement,
}
pub trait DurabilityObserver { fn reach(&self, point: FailPoint) -> Continue; }
pub enum Continue { Proceed, Abort }
```

**Local adapter layout.** `.giwri/store/objects/<domain>/<first-two-hex>/<remaining-hex>`; write to `.giwri/store/incoming/<pid>-<counter>`, `File::sync_all()` on the temp file, `fs::rename` onto the destination, then `File::sync_all()` on the opened parent directory. Existing destination with identical bytes converges; existing destination with different bytes is `ObjectIdentityConflict` and never overwritten.

**Semantic invariants enforced.**
1. `preserve` returns only after the durability barrier completed (`docs/crash-and-power-loss-durability-contract.md` §2).
2. `put_if_absent` converges with an identical concurrent write and never replaces different bytes under one identity.
3. `load` verifies the returned bytes against the digest before returning them; a mismatch is a typed integrity failure, never a silent substitution.
4. Interrupted insertion may leave unreferenced residue; that is valid and reclaimable.
5. Physical layout is never part of semantic identity — the same `ContentDigest` must round-trip through both adapters.

**Tests / conformance fixtures.** A `conformance` module exposing a suite parameterized over `impl PhysicalObjectStore`, run against both the local adapter and an in-memory adapter (which claims fewer capabilities). Cases 1–3 and 6 of `docs/storage-and-execution-view-semantics.md` §17. Concurrent identical `put_if_absent` from N threads. Different-bytes-same-id rejection. Corrupt-object-on-disk detection through `load`. Each `FailPoint` reached exactly once per `preserve`, in order, asserted by a recording observer.

**Migration concerns.** None — new crate, no existing caller.

**Deliberately unfinished after this slice.** No `RecordRegistry`. No trees (S2). No reachability/retention references. No chunking, packing, compression, or streaming API. No reclamation beyond the `remove` seam. No history migration.

- [x] 1.1 Write the parameterized `PhysicalObjectStore` conformance suite first (identity round-trip across adapters, concurrent identical put convergence, different-bytes rejection, absent-object behaviour, capability-gated skipping) against a not-yet-existing in-memory adapter.
- [x] 1.2 Write the `ContentStore` unit tests first: preserve→load round-trip per digest domain; load of corrupted bytes yields a typed integrity failure; `contains` does not imply durability; digest-domain mismatch rejection.
- [x] 1.3 Write the durability-observer tests first: every `FailPoint` reached in the documented order; `Continue::Abort` at each point leaves a state that a fresh `ContentStore` over the same directory classifies as either "value absent" or "value present and verifying" — never as a corrupt half-object.
- [x] 1.4 Create the `giwri-store` crate and implement `object_store` (trait, `PutOutcome`, `ObjectStoreCapabilities`, `ObjectStat`) and the in-memory adapter.
- [x] 1.5 Implement `local_objects`: directory layout, temp-write, file fsync, rename, parent-directory fsync, identity-conflict rejection, enumeration that propagates entry-level iterator failures as typed errors.
- [x] 1.6 Implement `content`: `ContentStore`, `Preserved`, verified `load`, domain routing.
- [x] 1.7 Implement `durability`: `FailPoint`, `DurabilityObserver`, `Continue`, no-op default, and wire the observer through both preserve paths.
- [x] 1.8 Implement `store_error` with codes that compose with `giwri_domain::ErrorCode` conventions; one typed error per invariant, shared by ordinary reads and later verification.
- [x] 1.9 Run the full validation gate (architecture check + its test, `cargo fmt --all --check`, pedantic Clippy with `-D warnings`, `cargo test --workspace`, `scripts/coverage.sh`).

---

### S2 — Merkle tree layer over the CAS

**Objective.** Preserve and load `TreeRecord`s through the CAS, and make `TreeRecord::resolve` safe against a hostile or malformed digest closure.

**Files.** `crates/giwri-store/src/tree_store.rs` (new); `crates/giwri-domain/src/tree.rs` (cycle/depth guard on `resolve`).

**Interfaces.**

```rust
impl<P: PhysicalObjectStore> ContentStore<P> {
    pub fn preserve_tree(&self, record: &TreeRecord) -> Result<Preserved>;
    pub fn load_tree(&self, digest: &ContentDigest) -> Result<TreeRecord>;
    pub fn resolve_path(&self, root: &ContentDigest, path: &LogicalPath)
        -> Result<Option<TreeEntry>>;
}
```

**Invariants.** Tree bytes are exactly `TreeRecord::encode()`; loading re-validates sortedness, duplicate names, and child-domain agreement through the existing `TreeRecord::new` path rather than a parallel decoder. `resolve_path` enforces a visited set and a depth ceiling and returns a typed error rather than looping (fixes D7). A tree may only be preserved after every child digest it names is preserved — enforced by requiring `Preserved` children or by an explicit closure check.

**Tests.** Deep tree round-trip; subtree sharing (unchanged subtree keeps its digest across a descendant); malformed stored tree rejected on load with the same typed error an ordinary read would give; forged cyclic closure terminates with `TreeClosureCycle`; depth-ceiling case; path resolution through symlink entries does not follow the symlink.

**Deliberately unfinished.** No directory walk (that is S9's Capture). No materialization (S10).

- [x] 2.1 Write the tree round-trip, subtree-sharing, and malformed-tree-rejection tests first.
- [x] 2.2 Write the cycle-guard and depth-ceiling tests first against a forged loader.
- [x] 2.3 Add the visited-set/depth guard to `TreeRecord::resolve` with a typed error.
- [x] 2.4 Implement `tree_store` (`preserve_tree`, `load_tree`, `resolve_path`) reusing `TreeRecord::new` as the sole validator.
- [x] 2.5 Run the full validation gate.

---

### S3 — `RecordId`, `RecordKind`, observation timing, authority context

**Objective.** Add the cross-cutting identity and provenance types every record family needs, in `giwri-domain`, before any record family exists — so no domain invents its own.

**Files.** `crates/giwri-domain/src/record.rs` (new), `crates/giwri-domain/src/time.rs` (new), `crates/giwri-domain/src/principal.rs` (new), `crates/giwri-domain/src/lib.rs`.

**Interfaces.**

```rust
pub enum RecordKind {
    Grimoire, RitualRevision, TetherResolution, Bloodline, BloodlineAdvance, GrimoireDerivation,
    GraphInstance, ExecutionContinuation, Activation, ResolvedInputSet, InputConflict,
    Waking, WakingResult, ActivationResolution, TerminalDisposition,
    Capture, PublishAttempt,
}
pub struct RecordId { kind: RecordKind, uuid: Uuid }   // UUIDv7-validated
pub struct ObservationTimestamp { utc_ms: i64, clock: ClockQuality }
pub enum ClockQuality { Synchronized, Unsynchronized, Unknown }
pub struct ObservationDuration { elapsed_ms: u64 }
pub struct PrincipalRef { kind: PrincipalKind, stable_id: Option<String>, label: Option<String> }
pub enum PrincipalKind { Human, Agent, Service, Unknown }
pub struct PrincipalUse { principal: PrincipalRef, selection_source: SelectionSource, assurance: Assurance }
pub enum InvocationCause { Direct { interface: Interface }, Workflow { graph_instance, activation, waking } }
pub struct AuthorityContext { timestamp, principal: PrincipalUse, invocation: InvocationCause,
                              executor: Option<ExecutorInstanceId>, message: Option<OperationMessage> }
```

**Invariants.** `RecordKind` is closed and versioned with the record schema. `RecordId` pairs kind with a v7 UUID and rejects non-v7. Timestamps are advisory chronology and carry no ordering authority — enforced by *not* providing `Ord` derived from `utc_ms` on any observation type, and by a test asserting no public API sorts observations by timestamp. Durations come from a monotonic clock and are persisted as elapsed milliseconds; no raw monotonic epoch is persistable. Principal selection precedence is `invocation_override > session_context > configured_default > unknown` and is implemented once, here.

**Tests.** v7 rejection of v4 UUIDs; `RecordKind` round-trips through its canonical keyword; timestamp/clock-quality serialization; duration survives a simulated wall-clock step (measure with a monotonic source, step a fake wall clock, assert the duration is unchanged) — readiness criterion 4 of `docs/persistence-schema-freeze-requirements.md`; principal precedence table exhaustively; explicit assertion that no heuristic (TTY, parent process, username) participates.

**Deliberately unfinished.** No configuration file for principal profiles (that is S16's CLI surface); no authentication; no operation-message authoring surface.

- [x] 3.1 Write the `RecordId`/`RecordKind` tests first: v7 validation, closed keyword round-trip, rejection of unknown kinds.
- [x] 3.2 Write the timing tests first: clock-quality variants, wall-clock-step-invariant duration, and an assertion that no exported API orders observations by timestamp.
- [x] 3.3 Write the principal-precedence tests first, covering all four precedence levels and the `unknown` fallback.
- [x] 3.4 Implement `record.rs`, `time.rs`, `principal.rs` and export them from `lib.rs`.
- [x] 3.5 Run the full validation gate.

---

### S4 — `RecordRegistry`, first durable adapter, transactional groups

**Objective.** The authoritative admission layer, backend-neutral, with Preserve-before-Record enforced structurally.

**Files.** `crates/giwri-store/src/record_registry.rs`, `crates/giwri-store/src/durable_registry.rs`, `crates/giwri-store/src/memory_registry.rs`, `crates/giwri-store/src/registry_conformance.rs`.

**Interfaces.**

```rust
pub struct RegisteredRecord { pub id: RecordId, pub digest: ContentDigest }

pub trait RecordRegistry {
    type Txn<'a>: RecordTransaction where Self: 'a;
    fn lookup(&self, id: RecordId) -> Result<Option<RegisteredRecord>>;
    fn enumerate(&self, kind: Option<RecordKind>) -> Result<Vec<RegisteredRecord>>;
    fn begin(&self) -> Result<Self::Txn<'_>>;
    fn capabilities(&self) -> RegistryCapabilities;
}

pub trait RecordTransaction {
    fn admit(&mut self, id: RecordId, body: Preserved) -> Result<()>;
    fn finalize(self) -> Result<Finalized>;    // durable and atomic on return
    // dropping without `finalize` abandons the transaction
}
```

`admit` takes `Preserved`, not `ContentDigest`. A caller physically cannot admit a record body it has not durably preserved. This is the whole point of S1's proof token.

**Backend recommendation.** `redb` (pure Rust, single-file, ACID, durable transaction finalization, no C toolchain, easy to instrument) as the first durable adapter; SQLite via `rusqlite` (bundled) as the documented fallback if `redb`'s durability behaviour fails the S5 conformance matrix. **The slice must produce a written adapter-capability matrix per `docs/storage-and-execution-view-semantics.md` §2.4 justifying the choice** rather than asserting it. Whichever is chosen, the API-identifier collision with the banned VCS verb is handled by S0's mechanical exemption; no GIWRI-authored identifier may use that verb.

The in-memory registry ships alongside, claims no durability, and exists to prove the trait is not backend-shaped.

**Invariants.**
1. `id -> digest` idempotent convergence; `id -> different digest` is an integrity failure that never overwrites.
2. A finalized transaction is durable and atomically visible; recovery exposes all admissions or none, never a subset.
3. No transaction may finalize while referencing a body whose `Preserve` has not completed — structurally guaranteed by the `Preserved` token, and additionally asserted by a defensive existence check in the durable adapter.
4. Secondary indexes are rebuildable from the admitted bodies and are never canonical identity — proven by a test that deletes the index tables and rebuilds them from enumeration.
5. Domain code touches no SQL, no WAL setting, no rename semantics: the conformance suite runs unchanged against both adapters.

**Tests.** `docs/storage-and-execution-view-semantics.md` §17 cases 4, 5, 6, 7. Idempotent re-admission. Collision rejection. Two-record atomic group (Grimoire + Root shape, using placeholder kinds) all-or-nothing across an abandoned transaction. Enumeration completeness propagating iterator failure. Index rebuild equivalence. `RegistryCapabilities`-gated skipping for the in-memory adapter.

**Migration concerns.** None yet — `giwri-lore` is untouched until S7.

**Deliberately unfinished.** No domain record families. No recovery orchestration (S5). No cross-replica absorption.

- [x] 4.1 Write the parameterized registry conformance suite first (idempotent convergence, collision integrity failure, atomic group all-or-nothing, enumeration completeness, capability gating) against both not-yet-existing adapters.
- [x] 4.2 Write the Preserve-before-Record tests first: a body preserved through `ContentStore` admits; a hand-constructed digest with no preserved body cannot be expressed through the API, and the defensive adapter check rejects it when constructed through the crate-internal escape hatch used by the test.
- [x] 4.3 Write the index-rebuild equivalence test first.
- [x] 4.4 Implement `record_registry` (traits, `RegisteredRecord`, `RegistryCapabilities`, `Finalized`).
- [x] 4.5 Implement `memory_registry`.
- [x] 4.6 Produce the adapter-capability matrix, choose the durable backend, and implement `durable_registry` with the registry `FailPoint` set (`BeforeTransaction`, `MidTransaction`, `BeforeFinalizationBarrier`, `AfterFinalizationBarrier`, `BeforeAcknowledgement`).
- [x] 4.7 Wire the durability observer through the registry path.
- [x] 4.8 Run the full validation gate.

---

### S5 — Durability and crash conformance

**Objective.** Prove the frozen local durability contract for the chosen adapters, and give every later slice a reusable crash harness.

**Files.** `crates/giwri-store/src/recovery.rs`, `crates/giwri-store/src/crash_conformance.rs`, `crates/giwri-store/tests/process_death.rs`, `crates/giwri-store/src/bin/crash_subject.rs` (test-only harness binary), `docs/` — none (documentation corrections are deferred to §13).

**Interfaces.** `pub fn verify(store, registry) -> VerificationReport` — the ordinary trusted verifier, an exhaustive orchestrator over the *same* primitives ordinary reads use, per `docs/storage-validation-and-verification.md`. It must not contain a second digest implementation, a second decoder, or a second key-matching rule. `RecoveryState` classification: `UnreachableResidue`, `TruthfulPartial`, `AmbiguousWaking`, `IntegrityFailure(kind)`.

**Invariants.** For every injected interruption, recovered state is either an explicitly valid partial state from `docs/crash-and-power-loss-durability-contract.md` §9 or a correctly surfaced storage/integrity failure — never a different successful history. Lack of acknowledgement is never evidence of non-completion: recovery inspects durable identity and retries idempotently.

**Failpoint matrix (the required minimum).**

*CAS:* before physical write; mid write; before logical install; immediately after logical install; before durability barrier; immediately after barrier; before acknowledgement.
*Registry:* before transaction; mid transaction; before finalization barrier; immediately after finalization barrier; before acknowledgement.
*Cross-layer:* Preserve succeeded / Record absent; Record finalized / external action not started; interruption while preserving terminal outputs; interruption before the terminal record transaction; interruption mid atomic terminal group; finalization succeeded / acknowledgement lost; interruption between two separately finalized porcelain primitives.

The cross-layer execution-side cases use placeholder record kinds in this slice and are re-run against real Waking/WakingResult records in S15.

**Power-loss strategy (explicitly separate from process death).** Three tiers, all delivered by this slice:
1. **In-process failpoint + reopen** — carries the coverage gate, runs in CI, proves *semantic* recovery classification.
2. **Process death** — `crash_subject` binary driven by `tests/process_death.rs`, SIGKILL at each failpoint via an environment-selected abort point; reopens the store and runs `verify`. Runs in CI. **Contributes nothing to coverage (D4)** — the code it exercises must be covered by tier 1.
3. **Device-level durability validation** — a documented, non-CI harness using `dm-log-writes` / `dm-flakey` (or a VM reset) to replay the write stream at arbitrary cut points against the chosen backend, producing a written **durability conformance report** checked into `agent-plans/` as evidence. Required once per backend, not per PR. This is the only tier that can substantiate the power-loss half of the contract; tiers 1–2 explicitly cannot, per §10 of the contract.

**Deliberately unfinished.** No execution records yet. No repair tooling. No cross-replica reconciliation.

- [x] 5.1 Write the recovery-classification tests first: each valid recovered state from §9 of the durability contract, and each invalid state, asserted to produce the documented classification.
- [x] 5.2 Write the CAS failpoint matrix tests first (seven points), each asserting the reopened store classifies correctly.
- [x] 5.3 Write the registry failpoint matrix tests first (five points).
- [x] 5.4 Write the cross-layer failpoint tests first (seven cases, placeholder record kinds).
- [x] 5.5 Implement `recovery::verify` as an exhaustive orchestrator over existing trusted primitives; assert by review and by a duplication check that it introduces no second hashing/decoding/key-matching implementation.
- [x] 5.6 Implement the `crash_subject` harness binary and `tests/process_death.rs`, SIGKILL at each named failpoint, reopen, verify.
- [ ] 5.7 Execute the tier-3 device-level validation for the chosen backend and record the durability conformance report in `agent-plans/2026-08-27-m2-durability-conformance-report.md`. _(deferred)_ — the report landed and names the runbook; the tier-3 execution needs a host with root and a spare block device, which S5 did not have. Tracked in `DEFERRED.md` under "Device-level power-loss durability validation".
- [x] 5.8 Run the full validation gate.

---

### S6 — History domain model above CAS + `RecordRegistry`

**Objective.** Implement the frozen history authority family as canonical CAS record bodies admitted through the registry. No storage code, no CLI.

**Files.** New crate `crates/giwri-history` (depends on `giwri-domain`, `giwri-definition`, `giwri-store`). Modules: `grimoire`, `ritual_revision`, `tether`, `bloodline`, `advance`, `derivation`, `record_body` (canonical JCS encoding of all six), `history_validation`, `history_error`, `history_query`.

**Interfaces.** The six record types exactly as frozen in `docs/history-authority-record-shape-sketch.md`: `Grimoire { id, authority, label? }`; `RitualRevision { id, grimoire, ancestry: Root | Parents([…]) | Unresolved, document_snapshot, normalized{ritual, fault_overlay?, run_metadata?}, normalization_schema, authority, authorship?, source? }`; `TetherResolution { id, subject, parents, authority }`; `Bloodline { id, grimoire, name, authority }`; `BloodlineAdvance { id, bloodline, target, observed_frontier (canonical sorted unique), authority }`; `GrimoireDerivation { id, source_revision, destination_root, authority }`. Derived queries: `effective_parents`, `tethered`, `scion`, `scion_claimants`.

**Invariants.** `RitualRevision` parentage strictly intra-Grimoire, enforced through the one shared validation path used by ordinary reads, absorption, and `verify` — a forged cross-Grimoire parent fails closed. `Unresolved` carries no partial parent set. Tether targets only `Unresolved` subjects; multiple tethers compose by set union; acyclicity preserved. Root authority lives only on `RitualRevision.ancestry = Root`; `Grimoire` has no root pointer. Grimoire + initial Root is the one atomic multi-record group. `BloodlineAdvance.observed_frontier` is canonically sorted and duplicate-free; first selection is `[]`. Scion is derived, never stored. Same-name Bloodlines after convergence are ambiguous, not resolved by recency. Multiple affirmative roots for one Grimoire fail closed.

**Tests.** Every validation invariant above, positive and negative. Derived-Scion queries over rival frontiers. Reticulate ancestry. The `docs/history-authority-record-shape-sketch.md` §14 whole-model example end-to-end. Atomic Grimoire+Root recovery under interruption. Truthful porcelain partial completion (revision with no advance; tether with no advance; Bloodline with no selection). Canonical record-body byte fixtures pinned per family.

**Deliberately unfinished.** `giwri-lore` still holds the old model; the CLI is unchanged; no import/absorption from the transitional layout yet (S7).

- [x] 6.1 Write the record-body canonical-encoding fixtures first (one pinned byte fixture per family, including optional-field omission).
- [x] 6.2 Write the validation tests first for each invariant: intra-Grimoire parentage, `Unresolved` targeting, tether union, acyclicity, root singularity, frontier canonicality, ancestry monotonicity.
- [x] 6.3 Write the derived-query tests first: `effective_parents`, `tethered`, `scion`, rival `scion_claimants`, ambiguous same-name Bloodline.
- [x] 6.4 Write the atomicity tests first: Grimoire+Root all-or-nothing; each truthful partial-completion state.
- [x] 6.5 Create `giwri-history` and implement the six record bodies over `CanonicalJson` and `ContentDigest`.
- [x] 6.6 Implement `history_validation` as one shared trusted path consumed by ordinary reads, absorption, and verification alike.
- [x] 6.7 Implement `history_query` derived predicates, with no persisted `tethered`/`scion`/membership state.
- [x] 6.8 Extend `recovery::verify` to traverse the history families through these same primitives. _Seam decision: `recovery::verify` is unchanged. `giwri-store` deliberately knows nothing about history, so teaching its walk the six families would have inverted the crate's dependency direction. `giwri_history::verify_history` is instead an orchestrator that calls `giwri_store::verify` for the substrate half and composes the store's existing public primitives — `RecordRegistry::enumerate`, `ContentStore::load` — for the semantic half, decoding through the one decoder and assembling through `HistoryClosure::absorb`. No second hashing, decoding, identity, or validation implementation exists on either side of the seam._
- [x] 6.9 Run the full validation gate.

---

### S7 — `giwri-lore` migration and retirement of the transitional layout

**Objective.** End M2 with one persistence architecture. `giwri-lore` becomes a thin domain façade over `giwri-history`; the `.giwri/lore/` JSON topology survives only as a one-way import path.

**Files.** `crates/giwri-lore/src/*` (substantial rewrite), `crates/giwri-lore/src/legacy_import.rs` (new, the only remaining reader of the old layout), `crates/giwri-definition/src/project.rs` (project binding fields), `crates/giwri-cli/src/ritual_command.rs`.

**Interfaces.** `LoreStore` is retired as a name. The façade exposes the accepted vocabulary: `GrimoireId`, `RitualRevisionId`, `BloodlineId`. `RegisteredRitual.head` is removed rather than renamed — selection becomes derived Scion. `BindingStatus::{Bound,Unbound}` is replaced by `Root | Parents | Unresolved` plus additive `TetherResolution`. `WorkflowLineageId` → `GrimoireId`; `DefinitionRevision(Id)` → `RitualRevision(Id)`.

Project binding lands in `giwri.toml` as ordinary configuration (`grimoire = "<GrimoireId>"`, `default_bloodline = "<BloodlineId>"`), which is a `project` domain surface change and therefore rides the same `giwri_schema` bump S8 introduces.

**Invariants.** The DRY-verification property of the existing `audit()` must be preserved before the old path is deleted: the new `verify` must enumerate every namespace, reuse the same trusted readers and the same shared semantic validator, propagate enumeration failures as typed errors, and surface the same stable machine codes. Preserve the behavioural contract with tests before replacing the old path, per CLAUDE.md.

**Migration concerns — the largest in the plan.**
- Behaviour preservation: the 126 existing inline tests encode real invariants (compare-and-set, divergence classification, apocryphal import, snapshot digest mismatch, revision-parent cycle detection, storage-key mismatch). Each must be re-expressed against the new model *before* the old implementation is removed, not after.
- `legacy_import` reads the old directories, reconstructs `RitualRevision`s (mapping `Bound` → `Parents([head])`, `Unbound` → `Unresolved`), preserves the exact `DefinitionRevisionId` UUIDs as `RitualRevisionId`s so copied observations still reconverge, preserves snapshot bytes into the CAS, and admits everything through the registry in dependency order. It never writes the old layout.
- Deletion of `StoreFiles`, `record_json`, `revision_records`, and `.giwri/lore/` writing happens in the *same* slice, guarded by the migrated test suite. Leaving it "temporarily" across a milestone boundary is exactly what the freeze forbids.
- CLI `ritual {track,status,record,snapshot,import,verify}` keeps its spelling for now (exact Grimoire/Bloodline CLI vocabulary is explicitly deferred in `DEFERRED.md`), but its semantics change: `record` no longer moves a mutable head; it records a `RitualRevision` and optionally, as a separate finalization, a `BloodlineAdvance`.

**Deliberately unfinished.** Grimoire/Bloodline CLI vocabulary; cross-replica absorption beyond identity convergence; Bloodline rename machinery; operation-message surface.

- [x] 7.1 Write the behaviour-preservation suite first: re-express every existing `giwri-lore` invariant against the new model, red, before touching the implementation.
- [x] 7.2 Write the `legacy_import` tests first: a populated old-layout fixture imports to an equivalent history closure with identical observation UUIDs and identical snapshot digests; a corrupt old-layout fixture fails closed.
- [x] 7.3 Write the project-binding tests first (`grimoire`/`default_bloodline` parsing, unknown-key rejection, absent-binding behaviour).
- [x] 7.4 Reimplement the `giwri-lore` façade over `giwri-history`; remove `RegisteredRitual.head`, `BindingStatus`, `WorkflowLineageId`.
- [x] 7.5 Implement `legacy_import` as the sole remaining reader of `.giwri/lore/`.
- [x] 7.6 Delete `store_files.rs`, `record_json.rs`, and `revision_records.rs`; confirm nothing writes the old topology.
- [x] 7.7 Add the project binding fields to `giwri-definition::project` under the bumped `project` domain schema.
- [x] 7.8 Repoint `giwri-cli::ritual_command` and its error codes; keep the machine-code taxonomy stable where the invariant is unchanged.
- [x] 7.9 Run the full validation gate.

---

### S8 — Authored surface: `ambiguous_retry`, closed capability vocabulary, `giwri_schema` 0.1.0

**Objective.** Close the surface gap that makes the frozen `ambiguous_retry` default underivable (D5), with the smallest correct change.

**Files.** `crates/giwri-definition/src/ritual.rs`, `document.rs`, `document_normalization.rs`, `elaborated_graph.rs`, `worked_example.rs`, `graph.rs`; `crates/giwri-cli` fixtures.

**The smallest correct change, and why each part is necessary.**

1. **`ambiguous_retry` becomes an optional Summon key** with closed values `"safe" | "unsafe"`, parsed as `Option<AmbiguousRetry>` so that *omitted* remains distinguishable from *explicitly declared with the derived value*. This distinction is load-bearing twice over: `docs/effect-ambiguity-and-retry-semantics.md` AR-03/AR-04 require provenance to record that an explicit declaration authorized or blocked replay, and the normalized-definition record digests what was authored, not what was defaulted.
2. **The V1 capability vocabulary closes.** `Runtime.capabilities` becomes `Vec<Capability>` over a closed enum. The V1 set is exactly `{ network }` — the only capability the worked example and the semantic documents actually use. Unknown capability strings become located validation errors rather than being silently accepted. Without this, `docs/effect-ambiguity-and-retry-semantics.md` §3's derived default is not computable, because GIWRI cannot decide whether an arbitrary string grants external-effect authority. This is deliberately *not* a generic external-operation taxonomy: `Capability` says what authority was granted, never what the process did with it.
3. **Effective external-effect authority** is derived by one function: `has_external_effect_authority(summon) = any binding with kind == Effect || any capability whose class is EffectCapable`. `network` is `EffectCapable`. That is the entire classification surface in M2.
4. **Effective `ambiguous_retry`** is derived by one function: explicit declaration if present, else `unsafe` if external-effect authority exists, else `safe`.
5. **`giwri_schema` bumps to `"0.1.0"`** — a breaking surface change while major is 0, per `docs/authored-surface-schema.md`. `SCHEMA_TABLE` gains an append-only row `("0.1.0", DomainSchemas { ritual: 0.1.0, fault_overlay: 0.0.1, project: 0.1.0 })`. `fault_overlay` deliberately does **not** move, demonstrating the domain-isolation property the table exists for. `project` moves because S7 adds binding fields; if S7 lands after S8, S8 introduces the row with `project: 0.1.0` and S8's own tests assert the project surface still parses, with S7 filling in the fields. Acceptance remains equality with `SCHEMA_VERSION`; older authored documents become a hard located error, which is the documented and intended behaviour before 1.0.0.

**Identity impact — state it plainly for reviewers.** Because `ritual` moves to `0.1.0` and the domain version is inside the digested normalized bytes, **every existing normalized-Ritual identity changes**, and therefore every elaborated-graph identity changes. `fault_overlay` identities are byte-identical across the bump. No durable history exists in the wild yet, so this costs nothing now; it is exactly the cost the append-only table was designed to make legible.

**Interfaces.** `AmbiguousRetry { Safe, Unsafe }`, `Capability { Network }` with `class() -> CapabilityClass { EffectCapable, Inert }`, `Summon::effective_ambiguous_retry()`, `Summon::has_external_effect_authority()`.

**Tests.** Parse/reject each keyword; unknown capability rejected with a located error naming the accepted set; normalization records `ambiguous_retry` only when authored; elaborated graph records the *effective* value always; the four derivation cases (no authority → safe; effect binding → unsafe; network capability → unsafe; explicit override in both directions); AR-01 through AR-06 of `docs/effect-ambiguity-and-retry-semantics.md` at the derivation level (the recovery half lands in S15); schema-table row pinning test extended; `fault_overlay` normalized bytes proven unchanged across the bump.

**Deliberately unfinished.** No recovery behaviour (S15). No richer capability/resource vocabulary. No timeout grammar (the authored `timeout` string stays verbatim until S13 needs to interpret it).

- [x] 8.1 Write the `ambiguous_retry` parse/normalize/elaborate tests first, including omitted-versus-explicit identity distinction.
- [x] 8.2 Write the closed-capability tests first: `network` accepted, unknown string rejected with a located diagnostic naming the accepted set.
- [x] 8.3 Write the effective-derivation tests first, covering all four cases plus both explicit overrides.
- [x] 8.4 Write the schema-bump tests first: the new `SCHEMA_TABLE` row, `0.0.1` now rejected as a located error, `fault_overlay` normalized bytes byte-identical across the bump, `ritual` normalized bytes deliberately changed.
- [x] 8.5 Implement `AmbiguousRetry`, `Capability`, `CapabilityClass` and the two derivation functions.
- [x] 8.6 Implement the schema bump and update `worked_example.rs` and every CLI fixture.
- [x] 8.7 Run the full validation gate.

---

### S9 — Standalone Capture

**Objective.** Import mutable project state into immutable GIWRI state, with a recorded observation — the ingress every execution needs (`project.capture`) and a useful user operation on its own.

**Files.** New module set in `crates/giwri-engine/src/capture.rs` (or a dedicated `giwri-project` crate if S9's reviewer judges `giwri-engine` is accumulating unrelated responsibility — the plan's preference is `giwri-engine::capture` to avoid a crate per noun).

**Interfaces.** `pub fn capture(root: &Path, config: &ProjectConfig, ctx: AuthorityContext) -> Result<CaptureOutcome>` producing a `TreeDigest` plus a `CaptureRecord { id: CaptureObservationId, tree, source_root_evidence, git_provenance?, authority }`.

**Invariants.** The canonical walk is deterministic and produces the `TreeRecord` encoding already frozen in `giwri-domain`. `.giwri/` and `.git/` are excluded **regardless of configuration** and are not listable in `giwri.toml`. Capture participation is decided by `giwri.toml` alone — no `.giwriignore` discovery. `include`/`exclude` use the existing `CapturePattern` node-and-descendants algebra with an insignificant trailing slash, not glob matching. Omitted `[capture]` captures the whole root minus reserved paths; explicit `include = []` is an intentionally empty Capture distinct from omission. Useless narrowing remains a loud located warning, not a rejection (the existing `CaptureWarning` behaviour). Capture composes Preserve and Record: content preserved first, observation admitted second. Two Captures of identical content share a `TreeDigest` and retain distinct observation identities. Symlinks are captured as symlink entries whose identity is the digest of the unresolved target bytes; they are never followed out of the root.

Git provenance (starting revision, ref or detached state, dirty summary) is recorded as an *observation* when a `.git` is present and readable, never as content identity, and its absence is never an error.

**Tests.** Determinism across two walks; identical content across two roots converges; `.giwri`/`.git` excluded even when configuration tries to include them; the four `[capture]` configurations (omitted, empty include, include+exclude refinement, useless narrowing warning); executable-bit fidelity; symlink handling including a symlink pointing outside the root; unreadable entry propagates a typed error rather than silently truncating the tree; Capture without a `GraphInstance` (readiness criterion 17); Preserve-before-Record ordering under interruption.

**Deliberately unfinished.** No Publish (S17). No project-state lineage/Chronicle/Promotion. No incremental/differential capture.

- [x] 9.1 Write the walk-determinism and content-convergence tests first.
- [x] 9.2 Write the exclusion tests first, including configuration attempting to include reserved paths.
- [x] 9.3 Write the `[capture]` configuration-matrix tests first, reusing existing `CaptureWarning` expectations.
- [x] 9.4 Write the enumeration-failure and symlink tests first.
- [x] 9.5 Write the Capture-record tests first: distinct observations over one tree; Preserve-before-Record ordering; standalone Capture with no GraphInstance.
- [x] 9.6 Implement the canonical walk producing `TreeRecord`s bottom-up, preserving through `ContentStore`.
- [x] 9.7 Implement the `CaptureRecord` body and its registry admission.
- [x] 9.8 Implement optional Git provenance observation.
- [x] 9.9 Run the full validation gate.

---

### S10 — Materialization and execution-view assembly

**Objective.** Turn immutable state plus a Summon's binding declarations into an ordinary private filesystem view, with no mutable alias into engine-authoritative storage.

**Files.** `crates/giwri-engine/src/materialization_cache.rs`, `crates/giwri-engine/src/execution_view.rs`, `crates/giwri-engine/src/view_assembly.rs`, `crates/giwri-engine/src/harvest.rs` (observation half only; the recording half is S13).

**Interfaces.** `MaterializationCache` (disposable acceleration state under `.giwri/cache/`, reconstructable, deletable without losing history); `ExecutionView { root: PathBuf, scopes: Vec<ResolvedScope> }`; `assemble(view_spec) -> Result<ExecutionView>`; `harvest_candidates(&ExecutionView) -> Result<Vec<HarvestCandidate>>`.

**Invariants.**
- `read` → ordinary content, non-writable where the platform can enforce it; `edit` → private writable descendant of immutable input; `create` → fresh private writable namespace hiding any inherited content at that path; `scratch` → fresh private writable, never a harvest candidate; `effect` → not ordinary CAS materialization.
- Reflink/clone fast path with ordinary-copy fallback; **observable contents must be identical either way** — proven by a test that materializes the same tree both ways and compares the resulting canonical tree digest.
- No symlink, hardlink, writable mount, or other alias from a process-visible path into authoritative CAS or registry storage. Asserted by a test that walks the assembled view and fails if any entry resolves into the engine-private root.
- All declared immutable inputs materialize successfully *before* execution may begin; failure is an infrastructure/staging failure, never an accidentally-missing declared input.
- Path scopes are node-and-descendants, trailing-slash-insensitive, composed by specificity through the existing `path_overlap` algebra — `read + edit` at equal scope yields one editable scope; `create`/`scratch` over `edit` is invalid.
- Deleting the materialization cache does not delete historical evidence.

**Tests.** §17 cases 8–15 of `docs/storage-and-execution-view-semantics.md`: staging failure prevents execution; reflink and copy produce equivalent content; `read /app/` + `edit /app/src/` permits creation under `/app/src/` and rejects writes elsewhere (enforcement asserted at the view level here and kernel-enforced in S12); equal-scope `read /app/` + `edit /app/` yields one writable scope; `create` begins fresh over inherited content; scratch never harvested even under maximal failure retention; invalid overlaps rejected deterministically with trailing-slash variants treated as one scope; backend change does not alter semantic identity. Plus: no-alias assertion; cache deletion is non-destructive.

**Deliberately unfinished.** No sandbox (S12) — this slice produces a directory tree, not a namespace. No terminal harvesting *records* (S13). No Linux read-only projection optimization.

- [x] 10.1 Write the binding-algebra view tests first (the eight §17 execution-view cases), red against a non-existent assembler.
- [x] 10.2 Write the no-alias test first: walk the assembled view and fail on any path resolving into `.giwri`.
- [x] 10.3 Write the reflink/copy equivalence test first (canonical tree digest of the view identical under both paths).
- [x] 10.4 Write the staging-failure test first: an unretrievable input prevents execution and is classified as infrastructure failure.
- [x] 10.5 Implement `materialization_cache` with reflink attempt and ordinary-copy fallback.
- [x] 10.6 Implement `view_assembly` over the existing `path_overlap` algebra and `ViewPath`.
- [x] 10.7 Implement `harvest_candidates` (observation only; scratch excluded structurally, not by policy).
- [x] 10.8 Run the full validation gate.

---

### S11 — Sandbox mechanism spike (bounded)

**Objective.** Decide the V1 Linux isolation mechanism on evidence, not on the draft's proposal, and produce a written recommendation before any sandbox code is written for real. Timeboxed; produces a spike report and a throwaway prototype, not landed production code.

**Files.** `agent-plans/2026-08-27-m2-sandbox-spike-report.md`; a prototype in a scratch worktree that is **not** merged.

**Question the spike must answer.** Can the isolation contract in §10 be satisfied on Linux **without any `unsafe` Rust in a GIWRI crate**, preserving the workspace-wide `unsafe_code = "forbid"` (D3)?

**The design being tested.** Instead of the draft's `clone(2)` + `pre_exec` composition, re-exec a dedicated `giwri-sandbox-helper` binary:

```text
engine assembles ExecutionView (S10)
    -> std::process::Command::new(helper).args(spec)
    -> helper main() runs entirely in safe code:
         unshare(CLONE_NEWUSER|NEWNS|NEWPID|NEWNET|NEWIPC|NEWUTS)   [nix: safe wrapper]
         write uid_map/gid_map                                       [ordinary file I/O]
         mount private tmpfs root, bind inputs ro, outputs rw,
             minimal /dev, pivot_root                                [nix: safe wrappers]
         apply Landlock ruleset                                      [landlock crate: safe]
         prctl(PR_SET_PDEATHSIG, SIGKILL)                            [nix: safe wrapper]
         setrlimit per declared ceilings                             [nix: safe wrapper]
         Command::new(user_argv).spawn()   -> child becomes PID 1 of the new PID namespace
         helper reaps and reports terminal facts on a pipe
```

The key insight to validate: `unshare(CLONE_NEWPID)` affects *subsequently created children*, so an ordinary `Command::spawn` after the unshare yields PID 1 in the new namespace — no `fork` and no `pre_exec`, and therefore no `unsafe`.

**Pass criteria (all must hold).**
1. No `unsafe` block in any GIWRI-authored crate; `unsafe_code = "forbid"` remains workspace-wide.
2. Unprivileged (no root, no setuid) on a stock Linux 6.x with unprivileged user namespaces enabled.
3. The child sees only its execution view: `.giwri`, the CAS, the registry, and the host root are absent from its mount namespace.
4. `read` scopes are not writable; `edit`/`create`/`scratch` scopes are writable; writes outside declared scopes fail.
5. Network is denied with no declared effect authority and reachable when granted.
6. Two concurrent Wakings cannot see or signal each other.
7. Killing the engine kills the Waking; no orphan survives.
8. A wall-clock timeout terminates the process group and yields a terminal classification.
9. Sandbox setup failure is deterministically distinguishable from user-code failure.
10. Per-Waking setup overhead is measured and reported (informational; no threshold).

**Fail behaviour.** If criterion 1 fails, the spike must report the *smallest* place `unsafe` is unavoidable and propose a scoped, justified per-crate `#![allow(unsafe_code)]` with the exact call sites — a deliberate, reviewed exception, not a workspace-wide relaxation. If criterion 2 fails on the target environment, the spike must report the required host configuration and propose the `sandbox_unavailable` classification path.

**Explicitly out of scope for the spike.** seccomp allowlists, cgroup v2 accounting, macOS/VM strategy, GPU device passthrough.

- [x] 11.1 Define the ten pass criteria as an executable checklist harness before prototyping.
- [x] 11.2 Prototype the re-exec helper composition in a scratch worktree.
- [x] 11.3 Evaluate each criterion and record measured evidence, including per-Waking overhead.
- [x] 11.4 Evaluate the fallback if unprivileged user namespaces are unavailable, and specify the `sandbox_unavailable` classification.
- [x] 11.5 Write `agent-plans/2026-08-27-m2-sandbox-spike-report.md` with the recommendation, the rejected alternatives, and the exact dependency set (`nix` features, `landlock`).
- [x] 11.6 Run the full validation gate on the (empty) tree change — the spike lands only the report.

---

### S12 — `giwri-sandbox`

**Objective.** Implement the mechanism S11 selected, as a replaceable boundary behind one trait.

**Files.** New crate `crates/giwri-sandbox` with a `giwri-sandbox-helper` binary target. Modules per the spike report. Linux-gated; a `Sandbox` trait with an explicitly-recorded unsandboxed development implementation.

**Interfaces.**

```rust
pub trait Sandbox {
    fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError>;
    fn kind(&self) -> SandboxKind;   // recorded on every Waking
}
pub enum SandboxKind { LinuxNamespaces, Unsandboxed }
pub enum SandboxError { Unavailable(reason), SetupFailed(stage), SpawnFailed(cause) }
```

**Invariants.** Every classification in `SandboxError` is deterministic and distinguishable from user-code failure. `SandboxKind` is recorded on the Waking so analysis can account for the difference — *sandbox-less execution is a development convenience, never a supported deployment mode*. Engine-private state is invisible by *absence* from the mount namespace, not by refusal. The helper is the only place platform primitives are called.

**Tests.** The ten S11 criteria as landed tests. Setup-failure injection at each stage produces the right classification. `PDEATHSIG` verified by killing a parent harness and asserting the child dies. Timeout terminates the whole process group, not just the leader. Concurrent sibling isolation. Network denial and grant. Unsandboxed mode records `SandboxKind::Unsandboxed`.

**Coverage note (D4).** Most of these are necessarily subprocess tests contributing nothing to coverage. The in-process portion — spec construction, argument encoding, error classification, handle lifecycle — must be unit-tested to 100% in `--lib`, with the kernel behaviour asserted separately in `tests/`.

**Deliberately unfinished.** seccomp (optional hardening, deferred with a `DEFERRED.md` entry); cgroup v2 accounting beyond `setrlimit`; macOS managed-VM strategy; GPU devices.

- [x] 12.1 Write the ten criteria as tests first, red.
- [x] 12.2 Write the setup-failure classification tests first, one per stage.
- [x] 12.3 Write the in-process unit tests first for spec encoding, argument construction, and error classification.
- [x] 12.4 Create `giwri-sandbox` and the helper binary; implement the composition from the spike report.
- [x] 12.5 Implement the `Unsandboxed` development implementation and its recording obligation.
- [x] 12.6 Add a `DEFERRED.md` entry for seccomp and cgroup v2 hardening.
- [x] 12.7 Run the full validation gate.

---

### S13 — Waking lifecycle and executor

**Objective.** The load-bearing execution slice: turn a resolved Activation into a durably authorized Waking, spawn it, classify its terminal outcome, harvest, Preserve, and Record atomically.

**Files.** `crates/giwri-engine/src/waking.rs`, `activation.rs`, `terminal.rs`, `slot_observation.rs`, `scheduler.rs`, `exec_records.rs`.

**Interfaces.** `Waking`, `WakingResult`, `ActivationResolution`, `TerminalDisposition` record bodies; `Executor::run(graph_instance, entries) -> Result<InstanceOutcome>`.

**The frozen ordering this slice implements.**

```text
resolve Activation inputs (S14)
   ├─ conflict → atomic { input-conflict fact + input_conflicted disposition }; no Waking
   └─ coherent ResolvedInputSet
        → reuse planning  [M2: always a miss; the seam exists and is recorded]
        → assemble + materialize private execution view (S10)   [failure = infrastructure, not a Waking]
        → Preserve Waking record body
        → RecordRegistry finalize Waking          ← the launch-authorization boundary
        → sandbox spawn (S12)                     ← only now may user code run
        → wait / timeout
        → classify terminal outcome
        → observe declared slots
        → evaluate persistence policy; harvest eligible edit/create state (never scratch)
        → Preserve outputs, evidence, and both terminal record bodies
        → atomic { WakingResult + ActivationResolution | terminal disposition }
        → clean up scratch and private execution state
```

**Invariants.**
- **No user process is spawned before its Waking is durably authoritative.** Asserted by a test that fails the registry finalization and proves no process was created.
- There is no separate durable launch-authorization event.
- A recorded Waking with no `WakingResult` is *potentially executed* and is never converted into a known failure.
- `WakingResult`, `ActivationResolution`, and terminal disposition are distinct roles. A retryable `WakingResult` leaves the Activation unresolved.
- Terminal classification distinguishes execution failure (spawn, timeout, kill, resource, infrastructure), contract failure (process ran, declared slots unsatisfied), and declared semantic outcome. Process exit status alone is not success.
- Slot observation is per slot: a missing/wrong-kind/malformed slot can make the Waking `contract_failed` while other slots still yield valid candidates. Collection slots parse as a single RFC 8259 JSON array and record the canonical JCS collection value under `DigestDomain::CollectionValue`; JSONL is rejected.
- `read` content is not re-preserved merely because it appeared in a view. Scratch bytes never enter the candidate set; only non-content accounting (size, cleanup status) may be retained.
- Every referenced immutable value completes Preserve before the terminal record transaction may finalize.
- The `timeout` authored string finally gains a grammar here (the minimum: integer + `s|m|h`), validated at parse time in a small `giwri-definition` addition folded into this slice.

**Tests.** Successful Waking end-to-end. Spawn failure, non-zero exit, timeout, and kill each produce a `WakingResult` with the right classification. Contract failure from a missing slot with another slot still observed. Collection slot happy path and malformed-JSON contract failure. Scratch never harvested even under maximal failure retention. Atomic terminal group all-or-nothing. Registry-failure-before-spawn proves no process ran. Retryable result leaves the Activation unresolved. Scratch and private state removed after terminal, with cleanup outcome recorded.

**Deliberately unfinished.** Exact reuse always misses. No retry *budget* policy beyond the recorded relationship. No revenance. No mapped expansion. No `ambiguous_retry` recovery behaviour (S15). No fault injection.

- [x] 13.1 Write the ordering-invariant tests first: registry finalization failure proves no process was spawned; the Waking record precedes spawn in the observed failpoint sequence.
- [x] 13.2 Write the terminal-classification tests first, one per class, including timeout and kill.
- [x] 13.3 Write the slot-observation tests first: per-slot independence, file/tree/collection kinds, malformed collection, missing path, wrong kind.
- [x] 13.4 Write the harvest tests first: scratch exclusion under maximal retention; `read` not re-preserved; edit/create retention by policy.
- [x] 13.5 Write the atomic terminal-group tests first: all-or-nothing across interruption; retryable result leaves the Activation unresolved.
- [x] 13.6 Write the cleanup tests first, including the recorded cleanup outcome field.
- [x] 13.7 Add the authored `timeout` grammar and its validation tests to `giwri-definition`.
- [x] 13.8 Implement the execution record bodies (`Waking`, `WakingResult`, `ActivationResolution`, `TerminalDisposition`) with pinned canonical byte fixtures.
- [x] 13.9 Implement the Waking lifecycle, terminal classification, slot observation, harvesting, and the atomic terminal record group.
- [x] 13.10 Implement scratch and private-state cleanup with recorded outcome.
- [x] 13.11 Run the full validation gate.

---

### S14 — Immutable Activation dataflow

**Objective.** Input assembly before reuse planning and before any Waking: the coherence algebra, `ResolvedInputSet`, and the pre-Waking `input_conflicted` atomic group.

**Files.** `crates/giwri-engine/src/input_resolution.rs`, `input_conflict.rs`, `projection.rs`.

**Interfaces.** `resolve_inputs(activation, predecessors) -> Result<Resolution>` where `Resolution` is `Coherent(ResolvedInputSet)` or `Conflicted(InputConflictFact)`. Never a partially-valid `ResolvedInputSet`.

**Invariants.**
- Data flows by immutable value reference. No lookup by producer name, pathname, insertion order, or "latest".
- Projections compose exactly when every process-visible node in their intersection has the same kind and the same immutable content. Disjoint scopes coexist; same-value/same-target is the trivial case; a broad tree and a narrower value compose when the narrow value is exactly the state already at that relative path.
- Contradiction terminalizes the Activation as `input_conflicted` **before any Waking exists**, with a deterministic overlap witness preserving participating sources and source classes, target paths, access semantics, and exact immutable values.
- Two different trees at one target never recursively union, even when their internal changed paths are disjoint.
- Coherent overlap creates no new semantic value and performs no merge.
- A retry uses exactly the Activation's existing `ResolvedInputSet`. An `input_conflicted` Activation has no Waking and is never retryable.
- `from` resolves against the producer's `ActivationResolution`; `evidence-from` resolves against the triggering failed Waking's retained candidates. Static routing validity is already enforced by `giwri-definition`; this slice enforces the runtime half.
- The conflict fact and the `input_conflicted` disposition finalize atomically in one registry transaction, with no `WakingResult`.

**Tests.** Cases 1–13 of `docs/state-transition-and-dataflow-semantics.md` §20 that do not require Publish or exact substitution: distinct descendants without clobbering; different tree digests at one `/app` path in two Activations; exact same-target convergence; broad/narrow composition; broad/narrow conflict; two different trees at one target conflict; `input_conflicted` order-only recovery routing; retry receives the original inputs despite newer branch states; input-conflicted Activation is never retryable; retained evidence requires an explicit binding. Plus the atomic conflict-group recovery case.

**Deliberately unfinished.** Reuse planning is a recorded miss. No revenance. No Gather.

- [x] 14.1 Write the coherence-algebra tests first: disjoint, exact-overlap, broad/narrow agreement, broad/narrow disagreement, two-different-trees-one-target.
- [x] 14.2 Write the conflict-witness tests first: the witness identifies the exact contradicting node, kind, and values, and is deterministic across runs.
- [x] 14.3 Write the retry-input-stability test first (newer branch state recorded while a retry is pending does not flow in).
- [x] 14.4 Write the atomic conflict-group tests first (fact + disposition all-or-nothing; no `WakingResult` synthesized).
- [x] 14.5 Implement `projection` (the composition algebra over `ViewPath` and tree digests).
- [x] 14.6 Implement `input_resolution` and the `ResolvedInputSet` record body.
- [x] 14.7 Implement `input_conflict` and its atomic admission.
- [x] 14.8 Run the full validation gate.

---

### S15 — Recovery and `ambiguous_retry`

**Objective.** Make restart truthful: reconstruct the frontier from recorded facts, classify ambiguous Wakings, apply the effective `ambiguous_retry` policy, and fail closed on integrity failures.

**Files.** `crates/giwri-engine/src/instance_recovery.rs`, `ambiguous.rs`; extensions to `giwri-store::recovery`.

**Invariants — the inferred-state table, implemented literally.**

```text
Activation, no Waking, no terminal disposition   -> no attempt authorized yet
conflict fact + input_conflicted disposition     -> terminal; never converted to a Waking
Waking, no WakingResult                          -> potentially executed; ambiguous_retry governs
WakingResult, Activation unresolved              -> another Waking may be permitted
ActivationResolution                             -> resolved for downstream dataflow
terminal disposition, no ActivationResolution    -> terminal without a semantic value
```

- Recovery never synthesizes `execution_failed`, `timeout`, or any terminal result merely to make ordinary retry policy applicable (AR-06).
- Effective `ambiguous_retry` = explicit declaration, else `unsafe` if external-effect authority exists, else `safe` (S8's derivation, consumed here).
- `safe` permits abandoning/fencing the incomplete private Waking and creating another Waking under ordinary limits. `unsafe` blocks automatic replay; the Activation stays unresolved pending explicit action.
- Provenance retains which Waking became ambiguous and which effective policy permitted or refused replay.
- Truthful porcelain partial completion is preserved, not rolled back.
- Integrity failures — registry authority whose required CAS content is unavailable, one `RecordId` with two body digests, a partially visible atomic group, an acknowledged value that no longer verifies — **fail closed**. GIWRI must not reinterpret history to hide them.
- Startup runs the ordinary trusted verifier over the same primitives ordinary reads use.
- Concurrent resumes create sibling `ExecutionContinuation`s rather than being prevented by locking.

**Tests.** AR-01 through AR-06 end-to-end with real Waking records. Each valid recovered state from the durability contract §9. Each invalid state fails closed with the documented typed error. Frontier reconstruction after interruption at each execution failpoint. `input_conflicted` survives resume without becoming retryable. Sibling continuation creation. Cross-layer failpoint matrix from S5 re-run against real execution records.

**Deliberately unfinished.** No operator reconciliation surface for blocked `unsafe` Activations beyond a diagnostic (an explicit `DEFERRED.md` entry). No cross-replica reconciliation.

- [x] 15.1 Write the inferred-state table tests first, one per row, driven from persisted state alone.
- [x] 15.2 Write AR-01 through AR-06 first as end-to-end recovery tests.
- [x] 15.3 Write the fail-closed integrity tests first, one per invalid recovered state.
- [x] 15.4 Write the frontier-reconstruction tests first at each execution failpoint.
- [x] 15.5 Implement `instance_recovery` and `ambiguous`.
- [x] 15.6 Re-run the S5 cross-layer failpoint matrix against real execution records and extend it where the placeholder kinds were insufficient.
- [x] 15.7 Add a `DEFERRED.md` entry for the operator reconciliation surface.
- [x] 15.8 Run the full validation gate.

---

### S16 — CLI and protocol surface

**Split into two PRs.** **S16a (sonnet)** — mechanical plumbing. **S16b (opus)** — `--why` execution explanations, which are semantics-sensitive.

**Objective.** Make M2 usable and inspectable: `awaken`, `capture`, machine output, and causal explanation over execution facts.

**Files.** `crates/giwri-cli/src/{cli.rs, execute.rs, awaken_command.rs, capture_command.rs, why_command.rs, error_code.rs}`, `crates/giwri-protocol/src/lib.rs`.

**S16a interfaces.** `giwri awaken <file> [--entry <name>…] [--project <path>] [--json]`; `giwri capture [--project <path>] [--json]`. Entry selection follows the frozen rule: one declared entry selects automatically; two or more require explicit selection and otherwise fail with a diagnostic enumerating the configured entries. The selected entry set is recorded in the effective instance configuration, never in the definition.

**NDJSON.** Add a streaming mode alongside the existing pretty-JSON envelope: `--json` keeps the single terminal envelope; a new `--events` (or `--json=stream`) emits one `MachineEnvelope`-shaped line per authoritative execution fact as it is recorded. `giwri-protocol` gains an `EventEnvelope` with the same `protocol_version`/`warnings` discipline. Events are *renderings of recorded facts*, never a second authority: nothing may be emitted before its record finalizes.

**S16b interfaces.** `giwri why waking <id>`, `giwri why activation <id>`, `giwri why input-conflict <activation-id>`. These must trace through recorded facts only — resolved inputs and their source classes, the Waking's effective envelope, the terminal classification, the harvested outputs — and must render Record and Publish as distinguishable operations (§17 case 16). Existing static `why {edge, summon, skipped-if}` is unchanged.

**Invariants.** Every CLI failure carries a stable machine code; the taxonomy stays shared between ordinary operation and verification (`docs/storage-validation-and-verification.md`). Human output goes to stdout with warnings on stderr, matching the existing convention. Usage errors remain exit-2 regardless of `--json`.

**Tests.** Entry-selection matrix (one entry, several entries with and without selection, unknown entry name). `awaken` happy path and each terminal class. `capture` standalone. NDJSON ordering: no event precedes its record's finalization, asserted by interleaving a durability observer. `--why` over each recorded execution shape. Error-code stability fixtures.

**Deliberately unfinished.** No daemon. No progress UI. No history CLI revocabulary (deferred). No Publish command unless S17 lands.

- [x] 16a.1 Write the entry-selection matrix tests first.
- [x] 16a.2 Write the `awaken` and `capture` output-shape tests first, human and JSON.
- [x] 16a.3 Write the NDJSON ordering test first (no event before finalization).
- [x] 16a.4 Implement `awaken_command`, `capture_command`, and the `EventEnvelope` protocol addition.
- [x] 16a.5 Extend `error_code` with the new stable codes and pin them with fixtures.
- [x] 16a.6 Run the full validation gate.
- [x] 16b.1 Write the `--why` execution-explanation tests first, one per recorded shape, including input-conflict and ambiguous Waking.
- [x] 16b.2 Write the Record-versus-Publish distinguishability test first.
- [x] 16b.3 Implement the execution `--why` questions over recorded facts only.
- [x] 16b.4 Run the full validation gate.

---

### S17 — Safe (create-only) Publish  *(pending the §2.3 boundary confirmation)*

**Objective.** One egress path, with no merge algorithm and no displacement machinery.

**Files.** `crates/giwri-engine/src/publish.rs`, `crates/giwri-cli/src/publish_command.rs`.

**Interfaces.** `giwri publish <content-selector> --to <path>`; `PublishAttempt { id: PublishAttemptId, source, destination, mode: Safe, destination_pre_state, outcome, authority }`.

**Invariants.** Safe Publish may create destination paths that do not exist and **must not overwrite or delete existing destination content**; a collision fails without mutating anything. Publish is an explicit effect with its own attempt record and is implied by neither Preserve nor Record. Publishing does not mutate or consume the source; the same tree may be published repeatedly. Publish cannot obtain workflow-authoritative CAS or registry access through filesystem aliasing (§17 case 17). Publish outcome ambiguity is recorded rather than resolved into a false success.

**Tests.** §20 cases 16 and 23 of `docs/state-transition-and-dataflow-semantics.md`; repeated publication of one source to several destinations as distinct attempts; collision refusal leaves the destination byte-identical; no-alias assertion.

**Deliberately unfinished.** Merge and force Publish, destination preservation, three-way merge, Git-branch/worktree destinations, and the built-in Publish graph node all move to M3 with a `DEFERRED.md` entry.

- [x] 17.1 Write the collision-refusal test first (destination byte-identical after refusal).
- [x] 17.2 Write the repeated-publication and source-immutability tests first.
- [x] 17.3 Write the no-alias test first.
- [x] 17.4 Implement `publish` in safe mode and the `PublishAttempt` record body.
- [x] 17.5 Implement `publish_command`.
- [x] 17.6 Add the `DEFERRED.md` entry for merge/force Publish and the built-in Publish node.
- [x] 17.7 Run the full validation gate.

---

## 4. Storage substrate plan

**Logical CAS interface.** `ContentStore<P: PhysicalObjectStore>` owning `ContentDigest` semantics, Merkle structure, integrity verification, and logical-to-physical mapping. `preserve` is durable on return; `load` verifies before returning. The `Preserved` proof token is the single mechanism that makes Preserve-before-Record structural rather than conventional — it is constructible only by a successful `preserve` and is the only thing a registry transaction will accept.

**First `PhysicalObjectStore` adapter.** Local loose objects at `.giwri/store/objects/<domain>/<aa>/<rest>`; temp-write in `.giwri/store/incoming/`, `sync_all` the file, `rename`, `sync_all` the parent directory. `put_if_absent` converges on identical bytes and raises `ObjectIdentityConflict` on different bytes. An in-memory adapter ships alongside, declaring fewer capabilities, to prove the trait is not filesystem-shaped.

**`RecordRegistry` interface.** `lookup` / `enumerate` / `begin`, with `RecordTransaction::{admit(RecordId, Preserved), finalize}`. `RegistryCapabilities` states what the adapter guarantees; the conformance suite skips only unclaimed properties and hard-fails claimed-but-unmet ones.

**First registry adapter.** `redb` recommended, SQLite the documented fallback, chosen in S4 against a written capability matrix per `docs/storage-and-execution-view-semantics.md` §2.4. Whatever wins, domain code sees only the trait: no SQL, no WAL setting, no rename semantics, no machine-global database.

**Canonical record-body plumbing.** Every record body is a canonical JCS value produced by the single `giwri_definition::CanonicalJson` encoder, digested under a per-family `DigestDomain`. `DigestDomain` gains the families it does not yet cover. Bodies live in the same logical CAS as files and trees. Each family owns its shape in its domain crate; `giwri-store` never learns what a `BloodlineAdvance` is.

**Transactional groups — exactly three in M2, each with a stated semantic reason.**
1. Grimoire + initial Root `RitualRevision` — ordinary creation must never leave a finalized rootless Grimoire.
2. Terminal `WakingResult` + the `ActivationResolution` or terminal disposition it determines.
3. Pre-Waking input-conflict fact + `input_conflicted` terminal disposition.

Everything else finalizes independently. A `BloodlineAdvance` is never folded into a `RitualRevision`'s transaction merely because one porcelain invocation produced both.

**Migration/absorption seam.** Backend replacement operates on logical admissions, not on a physical database file: enumerate `RecordId -> ContentDigest` from the old registry, absorb the same admissions into the new one. Bodies stay in the CAS with unchanged digests; identities stay UUIDv7; indexes rebuild from bodies. The S4 index-rebuild test is the proof this seam exists.

**Recovery/verifier interaction.** `recovery::verify` is an exhaustive orchestrator over the same trusted primitives ordinary reads use — enumerate each namespace, invoke the same readers and validators, resolve references through the same resolvers, collect independent per-object failures, and continue. Incomplete enumeration is itself a failure, never a silent skip. Error identity is shared: ordinary reads and `verify` report the same typed kinds.

---

## 5. History migration plan

**Sequencing decision: a parallel bounded workstream that starts after the substrate is conforming (S4), not an early prerequisite and not deferred past M2.**

Justified from dependency and risk, not convenience:
- *Not a prerequisite.* Making the whole execution branch wait behind a large rename-and-remodel migration would serialize the milestone behind its least urgent work. Nothing in the execution path reads history beyond a pinned normalized `RitualRevision`, which S7 can supply without having landed first.
- *Not deferred to M3.* `docs/record-registry-semantics.md` §7 and `docs/history-persistence-freeze-reconciliation.md` §6 are explicit that the M1 layout is transitional and its topology must not become architecture. Two persistence stacks alive across a milestone boundary is precisely the outcome the freeze forbids, and the second stack does not fsync (§1.4), so leaving it in place also leaves a non-conforming durability path in the product.
- *Starts after S4 rather than after S1.* The migration is the substrate's best conformance witness — 126 existing tests encoding real invariants — but it can only play that role once the registry exists.

**How the six families land above CAS + registry (S6).** Each is a canonical JCS record body preserved into the CAS and admitted under its UUIDv7 `RecordId`. Derived concepts stay derived: no `ScionRecord`, no `BloodlineInclusion`, no `tethered` boolean, no `UntetheredComponentId`, no `Grimoire.root_revision`, no `ProjectGrimoireBinding`. Project binding is ordinary `giwri.toml` configuration.

**How `giwri-lore` moves (S7).** The crate becomes a domain façade over `giwri-history`. `RegisteredRitual.head` is *removed*, not renamed — maintained selection becomes derived Scion over `BloodlineAdvance` history. `BindingStatus::{Bound,Unbound}` becomes `Root | Parents | Unresolved` plus additive `TetherResolution`. `WorkflowLineageId` becomes `GrimoireId`; `DefinitionRevision(Id)` becomes `RitualRevision(Id)`. The store-wide mutation lock disappears, replaced by registry transactions.

**Transitional compatibility, and its removal.** Exactly one artifact survives: `legacy_import`, a one-way reader of `.giwri/lore/{revisions,rituals,snapshots}` that reconstructs history records preserving the original observation UUIDs and snapshot digests, and admits them in dependency order. It never writes the old layout. `StoreFiles`, `record_json.rs`, and `revision_records.rs` are deleted in the same slice, guarded by the migrated test suite. `legacy_import` itself carries a `DEFERRED.md` entry with a removal trigger: it goes away once no pre-M2 project state remains in use.

**The invariant the migration must not lose.** The existing `audit()` derives its trust from calling the same functions ordinary reads call. The new `verify` must do the same, and the behavioural contract must be pinned by tests *before* the old path is replaced.

---

## 6. Project Capture and materialization plan

**Canonical immutable tree creation.** A deterministic filesystem walk producing `TreeRecord`s bottom-up: entries sorted bytewise by name, one of four closed kinds, each carrying its child `ContentDigest`. File payloads digest as raw bytes; symlinks digest their unresolved target bytes; the executable bit is the only mode information modeled. Novel content only is preserved — unchanged files and subtrees keep their identities, so descendants share structure.

**`.giwri` and `.git` exclusions.** Both are excluded unconditionally, regardless of configuration, and are never listable in `giwri.toml` (listing them would imply they are configurable). There is deliberately no `.giwriignore`: Capture participation is answered by `giwri.toml` alone, so there is one inspectable source of truth and no precedence rule.

**Capture provenance boundary.** Capture composes Preserve and Record: content becomes durable, then a `CaptureRecord` with its own `CaptureObservationId` and `AuthorityContext` is admitted. Two Captures of identical content share the `TreeDigest` and stay distinct observations. Git provenance — starting revision, ref or detached state, dirty summary — is recorded as an observation explaining where the state came from; it never replaces `ContentDigest` and its absence is never an error. Standalone Capture requires no `GraphInstance`, `Activation`, or `Waking`.

**Local materialization cache.** Disposable acceleration state under `.giwri/cache/`, holding fully expanded ordinary files. It is reconstructable, never authoritative, and deleting it must not delete historical evidence — asserted by a test.

**Execution-view assembly.** Reflink/clone attempted first, ordinary copy as fallback; the observable view must be identical either way. Path scopes are node-and-descendants with an insignificant trailing slash, composed by specificity through the existing `path_overlap` algebra.

**Binding behaviour.**

| Binding | Initial state | Authority in view | Harvest eligibility |
|---|---|---|---|
| `read` | existing immutable content | read-only where enforceable | never re-preserved |
| `edit` | existing immutable content | private writable descendant | eligible by terminal policy |
| `create` | fresh namespace hiding inherited content | private writable | eligible by terminal policy |
| `scratch` | fresh namespace | private writable | **never**, structurally |
| `effect` | external mutable reality | as declared | not ordinary CAS harvesting |

`read + edit` at equal scope composes into one editable scope initialized from the inherited content. `create` or `scratch` above an `edit` is invalid because the fresh ancestor removes the inherited base. `create` describes origin and persistence eligibility, not semantic output — outputs are declared by slots, so an `edit` scope may be exposed as an output with no `create`.

**The hard boundary.** No symlink, hardlink, writable mount, or other alias from a process-visible path into authoritative CAS or registry storage — enforced at assembly (S10, by walking the view) and mechanically by absence from the mount namespace (S12). All declared inputs must materialize before user execution begins; staging failure is infrastructure failure, never a missing declared input.

---

## 7. Waking / executor plan

Detailed in **S13**; summarized here against the frozen ordering.

- **Activation → Waking.** Input resolution (S14) precedes reuse planning; reuse planning precedes materialization; materialization precedes Waking authorization. A conflict terminalizes before any of it. Staging failure is not a half-created Waking.
- **Durable launch authority.** Preserve the Waking record body, finalize its registry admission, and only then spawn. There is no separate launch-authorization event, and the crash window between finalization and process creation is handled conservatively: *a recorded Waking with no `WakingResult` may have executed.*
- **Process spawn and sandbox boundary.** Through `Sandbox::launch` (S12). Sandbox setup failure classifies as infrastructure failure. `SandboxKind` is recorded on the Waking.
- **Timeout and resource handling.** Wall-clock timeout from the authored `timeout` (grammar added in S13) terminates the whole process group; `setrlimit` ceilings per the spike report. M2 promises timeout enforcement and basic resource ceilings — not cgroup v2 accounting, which is deferred.
- **Terminal classification.** Execution failure / contract failure / declared semantic outcome, with `input_conflicted` explicitly outside the Waking world. Exit status alone is never sufficient.
- **Output-slot observation.** Per slot, against the terminal view. File and tree slots resolve to canonical immutable values, normally without copying bytes for a tree (the subtree digest already exists). Collection slots parse a single JSON array and record the canonical JCS collection value under its own digest domain, which need not equal the producer artifact's byte digest.
- **Harvesting.** Binding kind determines eligibility; terminal persistence policy determines retention for that outcome. Scratch never enters the candidate set. Retained writable content not exposed through a slot stays evidence, never an unnamed downstream value.
- **Preserve-before-Record.** Outputs, evidence, and both terminal record bodies preserve before the terminal transaction may finalize.
- **Atomic terminal record.** `WakingResult` + `ActivationResolution` or terminal disposition, in one registry transaction, when that Waking determines the Activation's fate. A retryable result records alone and leaves the Activation unresolved.
- **Cleanup.** Scratch and private execution state removed after terminal, with the cleanup outcome recorded as a basic field even though rich residue enforcement is M7.

---

## 8. Recovery plan

Detailed in **S15**.

- **Startup verification** runs the ordinary trusted verifier over the persisted state, using the same primitives ordinary reads use. Incomplete enumeration fails the walk rather than being silently skipped.
- **Frontier reconstruction** comes from recorded facts alone: the inferred-state table in S15 is implemented literally, with no separate transition log.
- **Ambiguous Waking classification.** `Waking` present, `WakingResult` absent → potentially executed. Recovery never synthesizes a terminal result to make ordinary retry policy applicable.
- **Effective `ambiguous_retry`.** Explicit declaration wins; otherwise `unsafe` when any external-effect authority is declared (an `effect` binding or an effect-capable capability), else `safe`. `safe` permits abandoning/fencing the incomplete private Waking and creating another under ordinary limits; `unsafe` blocks automatic replay and leaves the Activation unresolved. Provenance retains which Waking was ambiguous and which effective policy governed.
- **Truthful partial completion is preserved,** not rolled back: a `RitualRevision` with no later `BloodlineAdvance`, a `TetherResolution` with no advance, a `Bloodline` with no selection, CAS residue with no admission — all valid.
- **Fail closed** on: registry authority whose required CAS content is unavailable; one `RecordId` admitted to two body digests; a partially visible atomic group; an acknowledged value that no longer verifies; evidence that user code could execute before its Waking was durably authoritative. GIWRI must not repair these by rewriting identity, selecting by recency, or pretending an object never existed.
- **Concurrent resume** creates sibling `ExecutionContinuation`s. No distributed locking; divergence is later reconciliation.

---

## 9. CLI and protocol plan

### 9.1 Minimum execution surface

`giwri awaken <file> [--entry <name>…]` and `giwri capture`, both honoring the existing global `--json` and `--project`. Entry selection follows the frozen rule (sole entry automatic; two or more mandatory with an enumerating diagnostic); the selected set lands in the effective instance configuration, never in the definition.

### 9.2 Output

The existing `MachineEnvelope` / `MachineErrorEnvelope` shapes are reused unchanged. NDJSON is added as a streaming event mode over the same `protocol_version`/`warnings` discipline. Events are renderings of recorded facts: **nothing is emitted before its record finalizes**, asserted by interleaving a durability observer in the test.

Existing `validate`, `inspect`, and static `why {edge, summon, skipped-if}` are unchanged. `why` gains execution questions (`waking`, `activation`, `input-conflict`) that trace recorded facts only and keep Record and Publish distinguishable. `ritual {track,status,record,snapshot,import,verify}` keeps its spelling while its semantics move onto the new history model (S7); the Grimoire/Bloodline CLI vocabulary stays deferred.

### 9.3 Required authored-schema changes

Two, landing together in **S8** under one `giwri_schema = "0.1.0"` bump:

1. **`ambiguous_retry`** — an optional Summon key with closed values `safe | unsafe`, parsed as `Option<…>` so *omitted* stays distinguishable from *explicitly declared*, because AR-03/AR-04 require provenance to record that an explicit declaration governed replay and because the normalized record digests what was authored. The normalized-definition record carries it only when authored; the elaborated graph carries the effective value always.
2. **A closed V1 capability vocabulary** — `capabilities` becomes a closed enum, V1 set `{ network }`, with unknown strings a located validation error. This is the minimum required to make the frozen effect-ambiguity default *derivable* (§1.6 D5). It is deliberately not a generic external-operation taxonomy: `Capability` records what authority was granted, never what the process did with it. It doubles as the sandbox's network-authority input (S12), so one closed vocabulary serves both the `ambiguous_retry` default and kernel enforcement.

Effective external-effect authority = any `effect` binding **or** any effect-capable capability. Effective `ambiguous_retry` = explicit declaration, else `unsafe` if that authority exists, else `safe`. Both are single functions with no second implementation anywhere.

`SCHEMA_TABLE` gains one append-only row: `0.1.0 → { ritual: 0.1.0, fault_overlay: 0.0.1, project: 0.1.0 }`. `fault_overlay` deliberately does not move, and a test pins that its normalized bytes are byte-identical across the bump. Because the `ritual` domain version lives inside the digested bytes, **every normalized-Ritual and elaborated-graph identity changes** — stated plainly for reviewers, and costless now because no durable history exists in the wild.

---

## 10. Isolation decision

### 10.1 Frozen behaviour (must hold regardless of mechanism)

Derived from `docs/storage-and-execution-view-semantics.md` §4–5, `docs/technical-spec.md` § *Workflow integrity and engine-private state*, and the Waking lifecycle:

1. Engine-private `.giwri`, CAS, and registry state are **invisible** to the Waking — enforcement is absence from the view, not refusal.
2. Process-visible scopes honour the declared read-only / private-writable split.
3. Sibling Wakings cannot observe, signal, or interfere with each other.
4. No ambient host filesystem access beyond the declared view.
5. Network is denied absent declared authority, and reachable when granted.
6. No orphaned Waking survives engine death.
7. Timeout and the resource ceilings M2 promises (wall-clock timeout, `setrlimit` CPU/memory/file-size) are enforced.
8. Scratch and private execution state are cleaned up, with the outcome recorded.
9. Sandbox, spawn, and infrastructure failures are deterministically classified and distinguishable from user-code failure.
10. Sandboxed versus unsandboxed execution is recorded on the Waking.

### 10.2 Draft mechanism (not frozen — `docs/execution-sandbox-isolation.md` is a draft stance)

Namespaces via `nix`, Landlock, seccomp BPF, `setrlimit`/cgroup v2, `PR_SET_PDEATHSIG`, `clone(2)` with a fork/exec setup window, and a macOS managed-VM strategy. Being written down does not freeze any of it.

### 10.3 Recommendation

**Run the bounded spike S11 before writing production sandbox code**, because the draft's composition collides with a hard repository constraint: `unsafe_code = "forbid"` versus `nix::unistd::fork` and `CommandExt::pre_exec`.

The design the spike tests — **re-exec a `giwri-sandbox-helper` binary that performs `unshare` + mount + `pivot_root` + Landlock + `PDEATHSIG` + `setrlimit` in safe wrappers and then `spawn`s the user command, becoming PID 1 of the new PID namespace** — plausibly satisfies the entire contract with no `unsafe` in any GIWRI crate, because `unshare(CLONE_NEWPID)` affects subsequently created children and therefore needs no `fork`.

**Acceptance criteria** are the ten pass criteria enumerated in S11. All ten must hold. If criterion 1 fails, the report must name the smallest unavoidable `unsafe` site and propose a scoped, reviewed per-crate exception — never a workspace-wide relaxation. If unprivileged user namespaces are unavailable in the target environment, the report must specify the required host configuration and the `sandbox_unavailable` classification path.

**V1 mechanism (subject to the spike):** Linux user + mount + PID + network + IPC + UTS namespaces, Landlock filesystem restriction, `PDEATHSIG`, `setrlimit`.

**Optional hardening, explicitly deferred with `DEFERRED.md` entries:** seccomp BPF allowlists, cgroup v2 accounting, the macOS managed-VM strategy, GPU/accelerator device passthrough, and the Linux read-only-projection execution-view optimization.

---

## 11. Test matrix

**Unit (in `src/`, `#[cfg(test)]`).** The only tests that count toward the coverage gate (D4). Every invariant in every slice must have in-process unit coverage even when its most convincing demonstration is a subprocess test. Continue the repository's existing convention of colocated tests; S0 should consider consolidating the per-file `assert_kind` duplication the audit found, but not at the cost of churning 126 tests mid-migration.

**Conformance suites (parameterized, in `src/`).** `PhysicalObjectStore` (S1), `RecordRegistry` (S4), execution-view semantics (S10). Each runs against at least two implementations, gated by declared capabilities. This is how backend replaceability is *proven* rather than asserted, and it is why the interfaces can stay specific enough to express GIWRI's actual atomicity and durability requirements.

**Crash / failpoint.** Three tiers, per S5: in-process failpoint+reopen (CI, coverage-bearing); SIGKILL subprocess (CI, not coverage-bearing); device-level write-stream replay (out-of-band, once per backend, produces a written durability conformance report). Tier 3 is the only tier that can substantiate the power-loss half of the contract; tiers 1–2 must not be presented as if it could.

**Recovery.** Every valid and invalid recovered state from `docs/crash-and-power-loss-durability-contract.md` §9, plus AR-01 through AR-06, plus frontier reconstruction at each execution failpoint.

**Sandbox / isolation.** The ten S11 criteria as landed tests in S12. Mostly subprocess; the in-process half must still reach 100%.

**CLI.** Existing `assert_cmd` integration tests continue in `tests/` (not coverage-bearing); the payload-construction and error-classification code they exercise must be unit-tested in `--lib`.

**Architecture invariants.** `scripts/architecture-check.sh` plus its `.test.sh` fixtures, extended in S0 with a valid and a forbidden fixture for the new exemption. Per `docs/engineering-rules.md`, the forbidden fixture must assert the expected diagnosis, not merely a nonzero exit.

**Gate, unchanged and non-negotiable.** `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `scripts/coverage.sh` at 100% lines / 100% functions / 99% regions. The region threshold is not to be lowered and is not an excuse for uncovered code.

---

## 12. Risk ledger

### 12.1 Architecture contradictions

**None found.** The closest candidate — the effect-ambiguity default being underivable from the current authored surface (D5) — is a surface gap inside a frozen semantic, resolvable additively in S8, not a conflict between two frozen semantics. No branch of this plan needs to stop.

### 12.2 Implementation decisions requiring a considered choice

| ID | Decision | Where | Default recommendation |
|---|---|---|---|
| I1 | Registry backend | S4 | `redb`, justified against a written capability matrix; SQLite documented fallback |
| I2 | Preserve-before-Record enforcement mechanism | S1/S4 | Type-level `Preserved` token rather than a runtime convention |
| I3 | Sandbox composition and the `unsafe` question | S11/S12 | Re-exec helper with `unshare`+spawn; no `unsafe` in any GIWRI crate |
| I4 | Closed V1 capability vocabulary | S8 | Exactly `{ network }`; unknown strings rejected |
| I5 | `ambiguous_retry` authored representation | S8 | `Option<AmbiguousRetry>` so omitted ≠ explicit |
| I6 | Crate for Capture and materialization | S9/S10 | `giwri-engine` modules, not a crate per noun |
| I7 | Safe Publish inside or outside M2 | S17 / §2.3 | Inside; merge and force to M3 — **needs coordinator confirmation** |
| I8 | Banned-verb exemption shape | S0 | Mechanical recognition of third-party identifiers, not a path exclusion |
| I9 | Authored `timeout` grammar | S13 | Minimum integer + `s\|m\|h`, validated at parse time |

### 12.3 Migration risks

- **M-1 (highest): the S7 history migration is the largest single slice.** 126 existing tests encode real invariants, and behaviour must be preserved before the old path is replaced. Mitigation: checklist item 7.1 makes the behaviour-preservation suite red *before* any implementation change, per CLAUDE.md.
- **M-2: the M1 store does not fsync.** Any pre-M2 project state was never durable in the contract's sense. `legacy_import` must not claim otherwise; it imports content and identities, and the resulting records get their durability from the new substrate.
- **M-3: partial migration risk.** If S7 stalls, M2 ends with two persistence stacks — precisely what the freeze forbids. Mitigation: S7 deletes the old modules in the same slice; do not accept a "temporarily retained" outcome across the milestone boundary.
- **M-4: the S8 schema bump changes every normalized-Ritual identity.** Costless now, but any fixture, golden file, or documentation example carrying a `0.0.1` digest must be regenerated in the same slice.
- **M-5: `ReservedNamespace` has no path binding yet.** Nothing maps `Cas`/`Admin`/`Provenance` to concrete subpaths. S1 establishes the first such mapping; it must go through `EnginePrivateRoot`, not be hardcoded a second time.

### 12.4 Platform risks

- **P-1: unprivileged user namespaces may be disabled** (hardened distributions, some containers, some CI). Mitigation: deterministic `sandbox_unavailable` classification plus documented host requirements; never a silent downgrade to unsandboxed.
- **P-2: reflink support varies** (btrfs/XFS yes, ext4 no, tmpfs no). Mitigation: correctness must never depend on the fast path; the equivalence test is mandatory.
- **P-3: Landlock requires Linux 5.13+ and its ABI is versioned.** Mitigation: best-effort ruleset with a recorded enforcement level; mount-namespace isolation remains the primary boundary and Landlock is defense in depth.
- **P-4: fsync semantics vary by filesystem and by virtualized storage.** This is exactly why tier-3 durability validation exists. GIWRI's promise is conditional on the storage stack honouring its own primitives, and the report must say which stack was validated.
- **P-5: macOS has no namespace equivalent.** M2 targets Linux. The managed-VM strategy stays a draft; macOS is a development-convenience `Unsandboxed` platform in M2, recorded as such on every Waking.

### 12.5 Performance questions to measure later, not design around now

- Whole-blob versus chunked physical representation; content-defined chunking thresholds.
- Per-Waking sandbox setup overhead (measured informationally in S11; no threshold).
- Materialization cost for large trees under copy versus reflink.
- Registry transaction latency under contention with `synchronous=FULL`-equivalent durability.
- Hashing throughput and the cost of verifying on every `load`.
- Index rebuild cost after a backend migration.

The backend-neutral benchmark workloads in `docs/storage-and-execution-view-semantics.md` §3 are M3 work. Do not pre-optimize against them.

---

## 13. Roadmap and documentation corrections

**Do not edit these during this planning task.** They should be corrected as implementation sequencing is finalized, ideally in one documentation PR after S4 lands and the sequencing is proven rather than merely planned.

**Done (2026-08-27), in the closing reconciliation slice.** Three of the nine corrections had already been discharged by the slice that owned the code: item 4 by S7, item 6 by S8 and S13, and item 7 by S0. The rest landed together once every slice had merged. Two of them reality contradicted, and the reconciliation records what is true rather than what was predicted: item 5 asked for seccomp and cgroup v2 to be *moved* into optional hardening, but the components table still described them as parts of the composition, so they were removed from it and the section now states plainly that nothing in the frozen behaviour depends on them; and item 8's tether-resolution and cross-Grimoire-fork entries could not be closed, because S6 and S7 landed their storage, validation, and derived queries while deliberately authoring neither — so both entries were narrowed to the authoring surface that genuinely remains rather than marked complete.

1. **`docs/roadmap.md` § Milestone 2 / Milestone 3 — the primary correction.** Move into M2: "Add local CAS and Merkle-style directory/state trees"; "Keep logical content identity independent of whole-file/chunk physical representation and physical location". Add to M2 explicitly: first `PhysicalObjectStore` adapter; backend-neutral `RecordRegistry` and first portable/local adapter; Preserve-before-Record durability ordering and registry transaction conformance; the history-store migration; standalone Capture. Leave in M3: exact reuse, deterministic event log and rich typed provenance, storage telemetry, `giwri reclaim plan` / cache eviction / unreachable collection, cross-replica import/merge idempotence, and (per §2.3) merge and force Publish. State plainly that the current M2 text is impossible as written, because it requires immutable trees and transactional result records that M3 was to provide.

2. **`docs/roadmap.md` § Milestone 2 bullet on `ambiguous_retry`.** It already names the correct semantics; add that the authored override requires a `giwri_schema` bump and a closed capability vocabulary.

3. **`docs/technical-spec.md` § Project and project-instance state.** The illustrated `.giwri/{store,runs,provenance,retention,admin}` layout does not match reality (`.giwri/lore/…` today, `.giwri/store/objects` + `.giwri/cache` after S1/S10). Correct it once the M2 layout is settled, and keep it explicitly labeled engine-private and non-addressable.

4. **`docs/definition-revision-store.md`.** Describes the transitional M1 store as current. After S7 it must either be retired or rewritten as the history-domain document above CAS + `RecordRegistry`, with the old layout described as historical.

5. **`docs/execution-sandbox-isolation.md`.** Promote from *draft architectural stance* to a normative isolation-contract document once S11's report lands: separate the frozen behaviour (§10.1 here) from the selected V1 mechanism, record the re-exec composition and the `unsafe_code` constraint that motivated it, and move seccomp, cgroup v2, and the macOS VM strategy into an explicit optional-hardening section.

6. **`docs/authored-surface-schema.md`.** Add the `0.1.0` mapping-table row, the `ambiguous_retry` key, and the closed capability vocabulary; move "the full runtime/capability vocabulary beyond the minimal V1 set" from *deliberately open* to *closed for V1, additive thereafter*.

7. **`docs/engineering-rules.md`.** Record the S0 exemption and its boundary (edited inside S0 because the rule change is the documented rule).

8. **`DEFERRED.md`.** Close "RecordRegistry and CAS durability conformance", "History authority implementation migration", "Intra-Grimoire ancestry verification", "RitualRevision tether-resolution implementation", "Cross-Grimoire fork and derivation implementation", and "Lightweight execution sandboxing" as their slices land. Open new entries for: seccomp/cgroup hardening (S12); merge and force Publish plus the built-in Publish node (S17); the operator reconciliation surface for `unsafe`-blocked Activations (S15); `legacy_import` removal (S7).

9. **`docs/storage-and-execution-view-semantics.md` §16.** After S4, annotate the frozen sequence with the slice that implements each step, so the sequence stays a checkable claim rather than an aspiration.

---

## 14. Recommended first implementation PR

**Slice S1 — logical CAS, `PhysicalObjectStore`, local adapter, durability primitives.**

**Why this one.** It is the bottom of the frozen sequence, it depends on nothing, it needs no change to any existing crate, and it establishes the three seams everything else is built on: the `PhysicalObjectStore` contract that makes backends replaceable, the `Preserved` token that makes Preserve-before-Record structural rather than conventional, and the `DurabilityObserver` failpoint boundary that every crash-conformance test in the milestone will use. Getting the `Preserved` token wrong here would leave Preserve-before-Record as a code-review obligation forever; getting it right makes the invariant unexpressible-to-violate.

It is also genuinely small: one new crate, no migration, no existing caller, no CLI surface, and roughly the size of `giwri-domain/src/tree.rs`.

**Acceptance criteria.**

1. `crates/giwri-store` exists as a workspace member depending only on `giwri-domain`.
2. `PhysicalObjectStore` is defined with `put_if_absent` / `get` / `contains` / `stat` / `remove` / `capabilities`, and `ObjectStoreCapabilities` makes the §2.4 adapter properties explicit and machine-checkable.
3. Two adapters exist — local loose-object and in-memory — and both pass the same parameterized conformance suite, with capability-gated cases skipped only where a capability is not claimed and hard-failing where it is claimed but unmet.
4. `ContentStore::preserve` returns only after the durability barrier (temp write → file `sync_all` → rename → parent-directory `sync_all` for the local adapter), and returns a `Preserved` token constructible nowhere else.
5. `ContentStore::load` verifies bytes against the digest before returning and raises a typed integrity error on mismatch.
6. `put_if_absent` converges with an identical concurrent write (proven with an N-thread test) and never replaces different bytes under one identity.
7. The same `ContentDigest` round-trips through both adapters, proving physical representation is not semantic identity.
8. All seven CAS `FailPoint`s are reached in the documented order, and `Continue::Abort` at each leaves a state a fresh `ContentStore` classifies as either "absent" or "present and verifying" — never a corrupt half-object.
9. Enumeration propagates entry-level iterator failures as typed errors rather than discarding them.
10. The full gate is green: architecture check and its test, `cargo fmt --all --check`, pedantic Clippy with `-D warnings`, the complete workspace test suite, and `scripts/coverage.sh` at 100/100/99.

**What it intentionally does not implement.** No `RecordRegistry` and no `RecordId` — a preserved body has no authority yet. No trees (S2), no domain record bodies, no history migration, no execution, no CLI surface, no recovery orchestration, no reachability or retention references, no chunking/packing/compression, no streaming API, and no reclamation beyond the `remove` seam existing on the trait. Crash *conformance* is limited to failpoint reachability and single-value recovery classification; the full matrix and the process-death and device-level tiers belong to S5.

**Dispatch.** Opus. Runs concurrently with S0, S3, S8, and S11 in separate worktrees — none of them touch `crates/giwri-store`, and only S0 touches the workspace `Cargo.toml` (S1 adds its member entry; expect a one-line merge conflict and resolve it by taking both).
