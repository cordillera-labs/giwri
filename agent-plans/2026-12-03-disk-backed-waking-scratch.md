# Plan: Disk-backed Waking scratch under an engine watchdog

**Date:** 2026-12-03
**Status:** In Progress
**Scope:** Move a sandboxed Waking's engine-provided scratch surface (`/tmp` and the home at `/home/giwri`) from a RAM-backed tmpfs to a per-Waking directory on disk beneath the engine's state directory. Many agents can then run in parallel without each pinning up to `DEFAULT_SCRATCH_BYTES` of host memory. The kernel's tmpfs `size=`/`nr_inodes=` bound is replaced by an engine watchdog that polls the directory's usage and stops the Waking with a typed refusal when it goes over. The Waking records this enforcement honestly as *monitored*, because writes can overshoot between polls.
**Consumes:** `agent-plans/2026-12-03-sandbox-home-etc-and-installable-base.md` (its 2.1 builds the scratch surface backing-agnostic: one surface is staged, its `tmp/` and `home/` subdirectories are bound at `/tmp` and `/home/giwri`, and the staging mount is detached; this plan swaps only how the surface is staged); `docs/waking-resource-ceiling-semantics.md` §2, §8 (the writable-scratch dimension, its measured mechanism) and §9 (enforce-or-refuse; `EnforcementStatus`); `docs/execution-sandbox-isolation.md` (resource table; facilities); `docs/persistence-schema-freeze-requirements.md` (additive widenings, the `execution_failed` detail layer, `WAKING_RECORD_SCHEMA`); `crates/giwri-engine/src/resource_ceilings.rs` (`EnforcementStatus`, `EffectiveResourceCeilings`, `DEFAULT_SCRATCH_BYTES`/`ENTRIES`); `crates/giwri-engine/src/reuse_key.rs` (`REUSE_KEY_LAYOUT`); `crates/giwri-sandbox/src/supervision.rs` and `linux_namespaces.rs` (`launch_stoppable`, the stop request); `crates/giwri-engine/src/terminal.rs` (detail codes).
**Owner decision (2026-12-03):** the bound is an engine watchdog over a disk directory, not a kernel quota, loop device or project quota. The directory sits on the same filesystem as the state directory, so btrfs reflinks work, and the design must also work on ext4.
**Does not implement:**
- any authored scratch ceiling: the dimension stays engine policy;
- moving the root tmpfs, the `/etc` facility or the secret facility to disk (the secret facility must stay in memory, `runtime-environment-and-secret-semantics.md` §8.0);
- a kernel-enforced quota on any filesystem;
- reflinking scratch content into Capture or harvest (the same-filesystem placement only keeps that possible);
- changing the unsandboxed path, which keeps recording the dimension as `not_established`.

## 1. Design

### 1.1 Placement and lifetime

- Each sandboxed Waking gets one directory, `<engine state dir>/scratch/<waking id>/`, holding `tmp/` (mode 1777) and `home/` (0755). The engine creates it beneath the project anchor, through the same anchored-creation path as the other engine-private directories, so it is always on the state directory's filesystem.
- The helper binds that directory at its staging point in place of mounting a tmpfs. Everything after staging (binding `tmp/` and `home/`, detaching the staging mount) is unchanged from the backing-agnostic 2.1.
- After the Waking ends, on every terminal path including a refusal, the engine removes the directory. Startup sweeps any `scratch/<waking id>/` whose Waking is not live in this process, the way the hermetic blob cache sweeps its leftovers. A crash leaves at most one sweepable directory per in-flight Waking, never unbounded growth.
- Ownership: the payload's identity maps to the invoking account (as for writable scopes), so files written there are the account's own and the engine can remove them.

### 1.2 The watchdog

- While the payload runs, the engine polls the directory's usage at a fixed interval: allocated bytes (`st_blocks × 512`, so sparse files and reflinked extents are counted as the filesystem charges them) and the number of entries, read by an anchored no-follow walk (`giwri_threshold::anchored_walk`), so a payload symlink cannot redirect the count.
- When either figure exceeds the bound, the engine sends the existing stop request (`launch_stoppable`) and terminalizes the Waking under a new detail code, `scratch_limit_exceeded`, beneath `execution_failed`. It is a typed refusal from the only mechanism that knows why it stopped the payload, which is the standard `persistence-schema-freeze-requirements.md` sets for registering a resource detail code.
- The interval is an engine constant, recorded beside the bound (see 1.3) so a historical Waking states the overshoot window it ran under. The walk cost grows with the entry count, and the entry bound caps it.
- Open question for review: whether the walk runs in the engine process or in a helper-side thread. The engine side keeps the helper out of the polling loop. Measure the walk cost at the default entry bound before choosing.

### 1.3 Persisted vocabulary and the reuse key

- `EnforcementStatus` gains a third value, `monitored`: the backend watched the dimension and would have stopped the payload over it, but a write between polls can exceed it. This revises the "two values and no third" statement in `resource_ceilings.rs` and §9's wording. Monitored is not best-effort: the record says exactly what held. It is an additive keyword widening, decoded like the existing two, with no `CANONICAL_RECORD_SCHEMA` change.
- The envelope's `ceilings` member records `scratch_status: "monitored"` and a new `scratch_poll_ms`, present only when the status is `monitored`. Adding a member is a `WAKING_RECORD_SCHEMA` question: absent on old bodies, so it must be decoded as optional or the schema bumped. Decide in review.
- The envelope feeds the reuse key, so the status change alone changes every new key. A tmpfs-era Waking (`enforced`) and a disk-era Waking (`monitored`) therefore never substitute for each other, which is correct because a payload can observe the difference (`statfs` on `/tmp` reports a different filesystem type and capacity). Bump `REUSE_KEY_LAYOUT` anyway, because the process-visible scratch filesystem changed shape, the same reasoning as the 2→3 bump for the home facility.

### 1.4 Docs

- `waking-resource-ceiling-semantics.md` §8 table row and §9: the mechanism becomes the engine watchdog, the status `monitored`, and the overshoot window is stated plainly. `ENOSPC` at the bound becomes a stop and a terminal detail code.
- `execution-sandbox-isolation.md` resource table and facilities: `/tmp` and the home are disk-backed per-Waking directories, and the root tmpfs is still the only RAM-backed construction surface.
- `persistence-schema-freeze-requirements.md`: register `scratch_limit_exceeded` and the `monitored` status.

## 2. Implementation checklist

### Step 1: tests first (red)

- [x] 1.1 `EnforcementStatus` round-trips `monitored`, an unknown keyword is still refused, and an envelope carrying `monitored` plus `scratch_poll_ms` encodes and decodes.
- [x] 1.2 Reuse key: the layout is the bumped value, and an `enforced` and a `monitored` envelope compute different keys.
- [x] 1.3 Watchdog unit, against a real directory: under the bound nothing happens; past the byte bound or the entry bound the stop is requested once and the detail is `scratch_limit_exceeded`; a symlink to a large file outside the directory is not counted.
- [x] 1.4 Real-sandbox conformance (`GIWRI_REQUIRE_SANDBOX`): a payload writing past the bound is stopped and terminalizes `execution_failed`/`scratch_limit_exceeded`; `/tmp` and `$HOME` are writable and share the directory; the directory is gone afterwards; a planted leftover is swept at startup.
- [x] 1.5 A test that the scratch directory and the state directory report the same `st_dev`.
- [x] 1.6 Confirm each new test fails for the stated reason before implementation. (Confirmed 2026-12-03 by `cargo check --tests`: every new test fails on the absent vocabulary or API it exercises — `Usage`/`usage_within`/`try_lock_exclusive`, `scratch_in`/`scratch_directory`, `SetupStep::ScratchSurface`, `EnforcementStatus::Monitored`, `scratch_poll`, `SCRATCH_POLL_INTERVAL`, `DetailCode::ScratchLimitExceeded`, `ScratchDirectory`/`watch`/`sweep`; the reuse-key layout pin asserts 5 against the current 4.)

### Step 2: implement (green)

- [ ] 2.1 Per-Waking directory creation beneath the state directory, removal on every terminal path, and the startup sweep.
- [ ] 2.2 The helper stages the scratch surface by binding the host directory rather than mounting a tmpfs (protocol: the request names the directory; bump the protocol version or rely on the closed field vocabulary, as the 2.2 `runtime` field did).
- [ ] 2.3 The watchdog and the stop path, and the `scratch_limit_exceeded` detail code.
- [ ] 2.4 `EnforcementStatus::Monitored`, the poll-interval member, and the reuse-key layout bump.
- [ ] 2.5 Docs (1.4).

### Step 3: validation

- [ ] 3.1 Measure on btrfs and on ext4: the walk cost at the default entry bound, and the overshoot observed with a fast writer at the chosen poll interval. Record both in `waking-resource-ceiling-semantics.md`.
- [ ] 3.2 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`: architecture checks, fmt, pedantic Clippy with warnings denied, the workspace tests, and the coverage gate, all passing. Run `cargo clean` after.
