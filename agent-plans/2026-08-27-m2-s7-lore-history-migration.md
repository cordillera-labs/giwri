# Plan: migrate giwri-lore onto the history substrate and retire the transitional layout

**Date:** 2026-08-27
**Status:** Complete
**Scope:** End M2 with one persistence architecture. `giwri-lore` becomes a thin domain
facade over `giwri-history` (Grimoire / RitualRevision / TetherResolution / Bloodline /
BloodlineAdvance / GrimoireDerivation) above the `giwri-store` CAS and `RecordRegistry`.
The transitional `.giwri/lore/{revisions,rituals,snapshots}` JSON topology, its
`StoreFiles` writer, its record encoders, and the store-wide `mutation.lock` are deleted;
the old layout survives only as a one-way `legacy_import`. Project binding moves into
`giwri.toml` under the already-reserved project 0.1.0 schema row.

**Consumes:** `giwri-history` (S6), `giwri-store` CAS + RecordRegistry + recovery (S1–S5),
the `giwri_schema` 0.1.0 row reserving `project: 0.1.0` (S8).

**Unblocks:** removal of the transitional M1 history vocabulary from `giwri-domain`;
Grimoire/Bloodline CLI vocabulary once the authority split has been exercised.

**Does not implement:** Grimoire/Bloodline CLI vocabulary (`ritual {track,status,record,
snapshot,import,verify}` keep their spelling); cross-replica absorption beyond identity
convergence; Bloodline rename; the operation-message authoring surface; the
`import`-into-an-identified-Grimoire (Unresolved) branch, which has no CLI spelling yet.

## Model mapping

```text
WorkflowLineageId            -> GrimoireId
DefinitionRevision(Id)       -> RitualRevision(Id)
RegisteredRitual.head        -> derived Scion over BloodlineAdvance history (REMOVED)
BindingStatus::Bound   []    -> Ancestry::Root
BindingStatus::Bound   [p..] -> Ancestry::Parents(p..)
BindingStatus::Unbound       -> Ancestry::Unresolved (+ additive TetherResolution)
compare-and-set on head      -> BloodlineAdvance against an exact observed frontier
store-wide mutation.lock     -> registry transactions; no last-writer-wins
.giwri/lore/**               -> logical CAS + RecordRegistry
```

## Implementation checklist

### 1. Project binding (red first)
- [x] Tests: `[ritual.<alias>]` binding parses `path`/`grimoire`/`default_bloodline`;
      unknown key rejected; wrong record kind rejected; absent `[ritual]` yields no
      bindings; a binding is resolvable by tracked path.
- [x] Implement `RitualBinding` and `ProjectConfig.rituals`.

### 2. Behaviour-preservation suite against the new model (red)
- [x] Divergence: clean / textual / semantic-by-domain, domain order, absent-domain identity.
- [x] Expected-frontier advancement replacing compare-and-set; stale frontier.
- [x] Divergence classification, rival scions, unselected bloodline.
- [x] Apocryphal import; content correspondence without provenance.
- [x] Snapshot digest mismatch; storage-key/record-body divergence; ancestry cycles.
- [x] Audit/verify completeness.

### 3. legacy_import tests (red)
- [x] Populated old-layout fixture imports to an equivalent closure with identical
      observation UUIDs and identical snapshot digests; import is idempotent/reconvergent.
- [x] Corrupt old-layout fixture fails closed with nothing admitted.
- [x] Import never writes the old layout.

### 4. Reimplement `giwri-lore` as a facade
- [x] `lore_error.rs` wrapping `HistoryError` / `StoreError`.
- [x] `divergence.rs` retargeted onto `RitualRevision`.
- [x] `lore_store.rs` facade over `ContentStore` + `DurableRecordRegistry` + `HistoryClosure`.

### 5. `legacy_import.rs`
- [x] Sole remaining reader of `.giwri/lore/{revisions,rituals,snapshots}`.

### 6. Delete the transitional layout
- [x] Remove `store_files.rs`, `record_json.rs`, `revision_records.rs` and every writer.

### 7. Repoint the CLI
- [x] `ritual {track,status,record,snapshot,import,verify}` onto the new model; `migrate`.
- [x] Error-code table: keep stable codes, add codes only where the model changed.

### 8. Validation
- [x] architecture-check, its test, fmt, clippy, workspace tests, coverage gate.
- [x] `DEFERRED.md` entry for `legacy_import` removal.

## Outcome

Landed as specified, with three things worth naming beyond the checklist.

**A defect the migration surfaced.** `giwri_history::record_observation` absorbed
a record into the live `HistoryClosure` *before* preserving and finalizing it, so
a storage failure left the in-memory history claiming a record the registry never
admitted — which would then validate the next operation against something that is
not there. It now proposes into a clone and adopts it only after the transaction
finalizes, exactly as `establish_grimoire` already did. Regression test:
`an_observation_whose_storage_failed_never_reaches_the_history`.

**A missing coherence check.** `LoreStore::resolve` accepted a binding naming one
Grimoire and another Grimoire's Bloodline. Both references were individually
valid, so the incoherence only surfaced later as a confusing cross-Grimoire
parentage refusal on the author's next edit. It is refused at resolve time now.

**One retired shape has no faithful expression.** A revision recorded `unbound`
while naming parents cannot become `Unresolved`, which carries no partial parent
set by construction. The importer refuses it and names the mismatch rather than
truncating the parentage into a claim the old record never made. Recorded in
`DEFERRED.md` under the importer's removal entry.
