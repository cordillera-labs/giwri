# Plan: Shared Storage Validation and Verification Refactor

**Date:** 2026-08-25
**Status:** Complete
**Scope:** Close the M1 `giwri-lore` verification gap by refactoring fundamental storage integrity checks into shared trusted primitives used directly by ordinary reads, absorption/replication paths, and exhaustive verification. `verify` becomes an orchestrator over the same functions the rest of the engine trusts rather than a parallel implementation of storage semantics.

**Consumes:** `docs/storage-validation-and-verification.md`, `docs/workflow-definition-lineage.md`, `docs/decentralized-project-state.md`, `docs/persistence-schema-freeze-requirements.md`, and the current `giwri-lore` M1 store on `feat/m1-revision-store`.
**Unblocks:** confidence in the M1 definition-history store before durable schema freeze; later Bloodline/Scion records; later Chronicle/Quill records; replication/import paths that need a single trust boundary; future generic storage verification.
**Does not implement:** Bloodline/Scion persistence, Chronicle/Quill persistence, Git integration, repair tooling, exact-content provenance redesign, actor/time schema additions, or the separate crash-durability/fsync blocker.

---

## Why this is a dedicated refactor

The current verifier catches some store damage, but storage truth is not yet established through one shared implementation path.

Today:

- `absorb_revision` verifies more derivable DefinitionRevision claims than `audit`;
- keyed readers decode records without universally proving that the embedded identity matches the storage key;
- content-addressed snapshot reads verify their digest, but this invariant is not expressed as a broader reusable storage abstraction;
- directory enumeration uses `.flatten()`, so iterator-level failures can be silently dropped;
- `audit` contains its own traversal/check logic rather than being almost entirely composition of ordinary trusted primitives.

The goal is not merely to make `verify` catch more corruption. The goal is to make duplication of a fundamental storage invariant structurally difficult.

> **One primitive, one invariant implementation, many callers. Verification expands coverage; it does not fork truth.**

---

## Design Decisions

1. **Same functions, not equivalent implementations.** If ordinary use and `verify` need the same invariant, they call the same function. Copying equivalent hashing, decoding, identity comparison, normalization, or key-validation logic into an audit path is a design failure.
2. **Trusted reads establish local invariants before returning values.** A keyed authority record is not trusted until its closed record shape decodes and its embedded identity agrees with the key used to locate it. Content-addressed bytes are not trusted until the bytes verify against the requested content identity.
3. **Validation is compositional.** Record-local validation, referenced-content validation, and graph/reference closure are separate reusable layers. A low-level lookup need not recursively audit the entire store, but any caller relying on a stronger claim invokes the shared stronger validator.
4. **`verify` orchestrates.** Its special responsibilities are complete enumeration, invoking shared trusted readers/validators, following reference closure, performing whole-graph structural checks that cannot belong to one object, collecting independent failures, and reporting aggregate status.
5. **Absorption/replication are not alternate trust paths.** Incoming durable records use the same record-local/content validators as local trusted reads. Additional insertion/conflict/reference-closure checks compose around those validators.
6. **Error identity is shared.** The same invariant failure produces the same `LoreErrorKind` and location semantics whether discovered during ordinary lookup, absorption, replication, or exhaustive verification.
7. **Complete enumeration fails closed.** A corrupt object discovered during a complete walk is a reportable store problem. A filesystem enumeration failure that prevents a complete walk means the audit cannot claim completeness and must fail rather than skip the entry.
8. **Divergence is not corruption.** Multiple children, multiple parents, sibling revisions, and future concurrent Bloodline/Chronicle advances are valid history shapes. Verification never infers a Scion, Quill, or other current frontier from recency, UUID ordering, filesystem order, or graph-leaf status.
9. **The current registered-Ritual `head` is transitional storage, not a generic history invariant.** M1 must verify the representation it actually stores, but the shared DefinitionRevision verifier must not encode “one current revision per Ritual” as a permanent law.
10. **Coverage remains strict while acknowledging the confirmed LLVM region artifact.** The repository gate requires 100% line and function coverage. Region coverage follows the documented threshold in `scripts/coverage.sh`, currently 99% only because LLVM emits spurious uncovered sub-expression/gap regions for exercised complex match/error-constructor arms. The threshold must not be lowered further or used to excuse genuinely uncovered code, and should return to 100% when the toolchain artifact is resolved.

---

## Target Primitive Layering

The implementation does not need these exact function names, but responsibility should converge on this shape:

```text
raw storage access
    read bytes / enumerate names / write bytes
        |
        v
keyed-record read
    locate by key
    -> read
    -> decode closed shape
    -> embedded identity == storage key
        |
        v
content-addressed read
    locate by content identity
    -> read
    -> verify digest/domain identity
        |
        v
record semantic validation
    DefinitionRevision + definition bytes
    -> construct DocumentIdentity
    -> recompute normalized identities
    -> verify schema/version claim
        |
        v
reference resolution / graph closure
    resolve parents and maintained references through ordinary trusted readers
        |
        v
exhaustive verify
    complete enumeration
    -> invoke the same layers
    -> collect independent failures
    -> whole-graph structural checks
```

A future generic storage layer should be able to reuse the same pattern for other keyed record families and content-addressed values without adding `audit_*` copies of their invariant logic.

---

## Implementation Checklist

### Step 0 — Pin current behavior and call graph

- [x] Re-read the current exact PR head before editing and inspect `lore_store.rs`, `store_files.rs`, `revision_records.rs`, `record_json.rs`, `lore_error.rs`, CLI error-code mapping, and existing lore-store tests.
- [x] Identify every current caller that reads a revision record, Ritual registration, or definition snapshot, and every caller that recomputes DefinitionRevision identities.
- [x] Write down the intended validation level of each public/internal read API before changing it so the refactor does not accidentally make ordinary point lookups perform whole-store traversal.
- [x] Confirm the exact current CI head is green before the refactor begins; if it is not, distinguish pre-existing failure from changes made by this plan.

### Step 1 — Tests first: pin the missing invariants

Add focused failing tests before changing implementation behavior.

- [x] Revision storage-key mismatch: a file keyed as revision `R1` containing embedded `revision = R2` is rejected by the ordinary trusted revision reader, not only by `verify`.
- [x] Ritual registration storage-key mismatch: a registration stored under identity `L1` containing embedded identity `L2` is rejected by the ordinary trusted registration reader.
- [x] Forged `normalized_definition` is rejected through the shared DefinitionRevision validator.
- [x] Forged optional `normalized_fault_overlay` is rejected through the same validator.
- [x] Forged optional `normalized_run_metadata` is rejected through the same validator.
- [x] False `definition_schema_version` is rejected through the same validator.
- [x] Missing parent remains a typed reference-closure problem.
- [ ] Cross-Ritual trusted parent/reference inconsistency is rejected if the currently settled record contract requires same-Ritual ancestry. _(deferred)_
- [x] A valid sibling-revision shape remains sound and is never reported as corruption.
- [x] A valid multiple-parent revision shape remains sound where the current schema permits it.
- [x] A revision-parent cycle is detected by the whole-graph verification layer if the current record surface can represent one.
- [x] A valid unreferenced preserved snapshot is accepted as preservation residue, not historical corruption.
- [x] A corrupt unreferenced snapshot is detected when the snapshot namespace is exhaustively verified.
- [x] Existing CLI `verify` aggregation behavior still collects independent object problems instead of stopping at the first corrupt record.
- [x] Add a deterministic test for enumeration failure propagation if the platform/test harness can induce one without brittle OS-specific behavior; otherwise test the lower-level enumeration error path directly.

### Step 2 — Harden fundamental `StoreFiles` primitives

- [x] Replace `.flatten()` in directory enumeration with explicit error propagation. Iterator-level errors must become typed `UnreadableStore` failures.
- [x] Preserve deterministic ordering of successfully enumerated names.
- [x] Keep raw byte-reading helpers narrow and clearly lower-level than trusted record/content reads.
- [x] Do not add audit-specific filesystem readers. Exhaustive verification must use the same namespace enumeration and byte access primitives as the rest of the store.

### Step 3 — Make keyed-record identity part of ordinary reads

- [x] Introduce/factor one keyed revision-record read path that receives the expected `DefinitionRevisionId`, decodes the record, and proves `record.revision == expected` before returning it.
- [x] Introduce/factor the equivalent keyed Ritual-registration read path and prove the embedded registration identity agrees with its filename/storage key.
- [x] Add one generic/stable error concept for storage-key versus embedded-identity disagreement unless the existing error taxonomy has a better reusable fit.
- [x] Route `revision`, `revisions`, parent resolution, status-related revision reads, absorption conflict checks, and `audit` through the same keyed revision reader.
- [x] Route registered-Ritual listing/lookup and `audit` through the same keyed registration reader.
- [x] Do not make a parallel `audit_revision_record` or `audit_registration` decoder.

### Step 4 — Factor one DefinitionRevision semantic validator

- [x] Extract the current derivable-identity checks from `absorb_revision` into one reusable function with one owner.
- [x] The shared validator must establish, from the record and exact definition bytes:
  - [x] `definition_text` names those exact bytes;
  - [x] the authored document identity can be constructed;
  - [x] `normalized_definition` recomputes exactly;
  - [x] optional normalized fault-overlay identity recomputes exactly;
  - [x] optional normalized run-metadata identity recomputes exactly;
  - [x] the recorded authored-schema version matches the document identity contract.
- [x] Preserve stable typed errors and exact member locations for each false claim.
- [x] Make `absorb_revision` call this shared validator directly rather than retaining a second implementation.
- [x] Make exhaustive verification call the same validator directly after loading the referenced definition through the ordinary content-addressed read path.
- [x] Audit all other callers: if any path relies on these derivable claims as trusted truth, route it through the same validator rather than assuming they were checked at insertion time.

### Step 5 — Keep content-addressed verification single-owned

- [x] Ensure snapshot/content reads have one function that verifies requested content identity against returned bytes.
- [x] Make ordinary snapshot use, revision semantic validation, absorption, and exhaustive verification all reuse that function where they obtain stored definition bytes.
- [x] Do not duplicate BLAKE3/domain-separation logic in `giwri-lore`; continue to rely on the shared `ContentDigest`/core identity implementation.
- [x] Where canonical structured identity is involved, continue to use the single canonical JSON/DocumentIdentity implementation rather than adding verifier-specific serialization.

### Step 6 — Refactor `LoreStore::audit` into orchestration

- [x] Make the revision namespace walk enumerate keys, call the ordinary keyed revision reader, then call the shared referenced-content/semantic validator.
- [x] Resolve every trusted parent through the ordinary trusted revision reader.
- [x] Build only the minimum in-memory graph/index needed for whole-store checks that cannot be expressed locally, such as cycle detection or same-Ritual ancestry constraints.
- [x] Make the Ritual-registration walk call the ordinary keyed registration reader and resolve its transitional M1 reference through the ordinary revision reader.
- [x] Enumerate the snapshot namespace independently so valid orphaned preserved values are distinguishable from corrupt content-addressed objects.
- [x] Preserve the current “collect independent problems and continue” behavior where the namespace walk itself remains complete.
- [x] If namespace enumeration cannot be completed, fail the audit operation itself; do not return a misleading partially-sound report.
- [x] Keep `audit` free of duplicate hashing, record decoding, normalized-identity construction, or key-comparison implementations.

### Step 7 — Structural history checks without VCS assumptions

- [x] Verify DefinitionRevision parent references as explicit history relationships, not as a linear latest-state chain.
- [x] Permit legitimate sibling revisions and multiple leaves.
- [x] Permit multiple parents where the current definition-history schema allows explicit reconciliation ancestry.
- [x] Detect cycles if they are representable.
- [x] Verify Ritual association/identity relationships required by the settled schema without inferring one globally current revision.
- [x] Keep current `RegisteredRitual.head` checks isolated as validation of the transitional M1 registration record.
- [x] Add comments/docs making clear that later Bloodline/Scion verification will compose the same keyed/read/reference primitives rather than alter revision validity.

### Step 8 — Error and CLI reconciliation

- [x] Add/update `LoreErrorKind` only where a genuinely new primitive invariant needs representation; prefer reusable integrity errors over audit-specific names.
- [x] Update CLI stable machine-code mapping for any new error kind.
- [x] Prove the same primitive failure receives the same machine code whether found during ordinary use or inside `giwri ritual verify`.
- [x] Keep `verify` report semantics: sound store returns success; discovered store problems are report data/exit status; inability to perform a complete audit is an operation failure.

### Step 9 — Documentation reconciliation

- [x] Update `docs/definition-revision-store.md` so its as-built `verify` description matches the shared-primitive architecture and actual coverage.
- [x] Update `docs/storage-validation-and-verification.md` only if implementation reveals a necessary refinement; do not weaken its central DRY law to fit expedient code.
- [x] Update any current implementation notes that still imply `audit` has a separate validation path.
- [x] Do not prematurely replace transitional M1 registration vocabulary with Bloodline/Scion storage types that do not yet exist.

### Step 10 — Quality gate and adversarial review

- [x] Run repository architecture rules.
- [x] Run `cargo fmt --check`.
- [x] Run pedantic Clippy with warnings denied.
- [x] Run the complete workspace test suite.
- [x] Run the repository coverage gate: 100% lines, 100% functions, 99% regions (the region gate is 99% due to a confirmed LLVM instrumentation artifact in complex match arms — see `scripts/coverage.sh` policy comment). Coverage runs with `--lib` only; integration tests in `tests/` are excluded from instrumentation.
- [x] Perform a final code search/review for duplicated implementations of:
  - [x] keyed-record identity agreement;
  - [x] snapshot/content digest verification;
  - [x] DefinitionRevision normalized-identity/schema verification;
  - [x] record decoding for the same record family;
  - [x] content-digest construction/canonicalization.
- [x] Inspect the final `audit` implementation and justify every validation operation that remains there as either orchestration, exhaustive enumeration, error collection, or a genuinely whole-graph invariant.
- [x] Require exact-head CI success before considering the plan complete.

---

## Required Regression Matrix

| Fault / state | Ordinary trusted access | Absorption / ingestion | `verify` |
| --- | --- | --- | --- |
| Revision key != embedded revision | reject via shared keyed reader | reject/conflict before trust | same rejection collected |
| Registration key != embedded identity | reject via shared keyed reader | n/a/current path as applicable | same rejection collected |
| Snapshot bytes != requested digest | reject via shared content reader | reject | same rejection collected |
| Forged normalized definition identity | reject whenever claim is trusted | reject via shared semantic validator | same rejection collected |
| Forged overlay/run metadata/schema claim | reject whenever claim is trusted | reject via shared semantic validator | same rejection collected |
| Missing parent | resolve failure | reject when closure required | report reference problem |
| Valid sibling revisions | valid | valid | sound |
| Valid orphan preserved snapshot | valid content, no history claim | valid | sound/residue, not corruption |
| Corrupt orphan snapshot | reject if addressed | reject if ingested | report corruption |
| Enumeration cannot complete | n/a for unrelated point read | n/a | audit operation fails |

The table is not permission to implement three paths. Each row should converge on the same primitive function wherever the invariant is the same.

---

## Explicit Non-Goals

- Implementing Bloodline, Scion, Chronicle, or Quill durable record families.
- Renaming transitional M1 storage/API fields solely to anticipate those future record families.
- Designing Git branch/Chronicle auto-sync.
- Solving exact-content correspondence/provenance recovery semantics.
- Adding author/actor or wall-clock fields to DefinitionRevision records.
- Solving file/directory `fsync` ordering or power-loss durability in this pass.
- Building a repair, salvage, quarantine, or rewrite command.
- Turning every point lookup into a transitive whole-store audit.
- Creating a generic trait/framework merely for abstraction aesthetics when the existing concrete functions can express one-owner invariants cleanly.

---

## Exit Criteria

- Every fundamental integrity invariant implemented in this scope has one canonical implementation owner.
- Ordinary trusted readers cannot return a keyed record whose embedded identity disagrees with its storage key.
- Content-addressed definition reads always verify the requested content identity through one shared function.
- `absorb_revision` and `verify` literally call the same DefinitionRevision semantic validator for derivable identity/schema claims.
- `verify` contains no duplicate hashing, canonicalization, record-decoding, or key-identity implementation that exists elsewhere.
- Directory enumeration cannot silently drop an entry-level filesystem error.
- `verify` independently covers preserved snapshots and treats valid unreferenced preserved content as legitimate residue rather than fabricated history or corruption.
- Legitimate sibling/divergent revision history remains valid; recency/topology never determines a current history reference.
- The current M1 registration reference is verified without becoming a permanent definition-history assumption.
- Equivalent invariant failures produce the same typed error/machine code across ordinary access, ingestion, and exhaustive verification.
- Architecture rules, formatting, pedantic Clippy, full tests, and the repository coverage gate (100% lines, 100% functions, 99% regions — see `scripts/coverage.sh`) pass on the exact final PR head.