# Plan: Disk-backed Waking scratch under an engine watchdog

**Date:** 2026-12-03
**Status:** Complete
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

## 1.5 Decisions resolved during execution (2026-12-03)

**Watchdog location: the engine.** Measured first, as 1.2 asked. One no-follow
`usage_within` walk of 65,536 entries on this host's ext4 state directory took
0.58–0.86 s, median ≈ 0.63–0.66 s, whether the tree was 256 directories of 255
files or one flat directory, in release and debug builds alike; `find -printf
'%b'` over the same tree took 0.61–0.71 s, so the figure is the host's `fstatat`
cost (≈ 10 µs an entry), not the walk's. A 100-entry scratch took ≈ 1 ms. A
helper-side thread would pay exactly that walk too, from inside the namespace,
and would need a new report kind on the helper protocol to say why it stopped
the payload; the engine side keeps the helper out of the polling loop, already
holds the stop request every group stop uses, and is the mechanism that then
records the cause. Nothing in the measurement argued for the helper, so the
watchdog is an engine thread scoped to the payload's wait
(`Executor::run`, `scratch_watchdog::watch`). Every sandboxed launch is now a
stoppable one (the gate's stop request when one gates the attempt, a private one
otherwise).

**`scratch_poll_ms` vs `WAKING_RECORD_SCHEMA`: optional member, no bump.**
`docs/persistence-schema-freeze-requirements.md` does not require a bump here.
Schema 4's bump was required because the decoder would otherwise have had to
*invent* a declared reuse policy for an older body. This member is the opposite
case: it is present exactly when `scratch_status` is `monitored`, and no body
written before this change can say `monitored`, so an older body's absence of the
member is precisely what it means. The decoder reads it as optional and refuses
only disagreement (an interval beside a status that watched nothing, or
`monitored` without one). `monitored` itself is an additive keyword decoded like
the other two. `CANONICAL_RECORD_SCHEMA` is untouched; `REUSE_KEY_LAYOUT` moved
to 5, as 1.3 planned.

**Poll interval: 500 ms** (confirmed on btrfs 2026-12-04, item 3.1b). End to end through the real sandbox, a busybox `dd`
writing ≈ 400 MiB/s into `/tmp` was always stopped with
`scratch_limit_exceeded`. Largest file seen past the 1 GiB bound: 15–76 MiB at
250 ms (3 runs), 28–136 MiB at 500 ms (6 runs), 13–269 MiB at 1 s (3 runs).
500 ms keeps a fast writer's overshoot near a tenth of the bound while costing,
for a scratch sitting near the entry bound, about half of one core in walks
rather than about three quarters at 250 ms.

**Scope notes a reviewer should see.** The helper protocol moved to version 9
(the request names the directory and no longer carries the tmpfs bound), and the
sandbox's `SetupStep::ScratchBound`/`UnavailableReason::ScratchBoundUnavailable`
were retired and `ScratchTmpfs` renamed `ScratchSurface` (`scratch-surface`),
because nothing produces a mount bound any more. `ScratchBound` moved from
`giwri-sandbox` to `giwri-engine`: the sandbox names a directory and bounds
nothing. A scratch tree the watchdog cannot measure (a directory the payload
closed to its own owner) is stopped as `scratch_limit_exceeded` rather than left
unwatched. Removal uses `std::fs::remove_dir_all`, as the attempt-root discard
already does for payload-written trees, so a payload that leaves an unremovable
directory there yields a recorded `failed` cleanup, as a writable scope does.

## 2. Implementation checklist

### Step 1: tests first (red)

- [x] 1.1 `EnforcementStatus` round-trips `monitored`, an unknown keyword is still refused, and an envelope carrying `monitored` plus `scratch_poll_ms` encodes and decodes.
- [x] 1.2 Reuse key: the layout is the bumped value, and an `enforced` and a `monitored` envelope compute different keys.
- [x] 1.3 Watchdog unit, against a real directory: under the bound nothing happens; past the byte bound or the entry bound the stop is requested once and the detail is `scratch_limit_exceeded`; a symlink to a large file outside the directory is not counted.
- [x] 1.4 Real-sandbox conformance (`GIWRI_REQUIRE_SANDBOX`): a payload writing past the bound is stopped and terminalizes `execution_failed`/`scratch_limit_exceeded`; `/tmp` and `$HOME` are writable and share the directory; the directory is gone afterwards; a planted leftover is swept at startup.
- [x] 1.5 A test that the scratch directory and the state directory report the same `st_dev`.
- [x] 1.6 Confirm each new test fails for the stated reason before implementation. (Confirmed 2026-12-03 by `cargo check --tests`: every new test fails on the absent vocabulary or API it exercises — `Usage`/`usage_within`/`try_lock_exclusive`, `scratch_in`/`scratch_directory`, `SetupStep::ScratchSurface`, `EnforcementStatus::Monitored`, `scratch_poll`, `SCRATCH_POLL_INTERVAL`, `DetailCode::ScratchLimitExceeded`, `ScratchDirectory`/`watch`/`sweep`; the reuse-key layout pin asserts 5 against the current 4.)

### Step 2: implement (green)

- [x] 2.1 Per-Waking directory creation beneath the state directory, removal on every terminal path, and the startup sweep.
- [x] 2.2 The helper stages the scratch surface by binding the host directory rather than mounting a tmpfs (protocol: the request names the directory; bump the protocol version or rely on the closed field vocabulary, as the 2.2 `runtime` field did).
- [x] 2.3 The watchdog and the stop path, and the `scratch_limit_exceeded` detail code.
- [x] 2.4 `EnforcementStatus::Monitored`, the poll-interval member, and the reuse-key layout bump.
- [x] 2.5 Docs (1.4).

### Step 3: validation

- [x] 3.1 Measure on ext4: the walk cost at the default entry bound, and the overshoot observed with a fast writer at the chosen poll interval. Record both in `waking-resource-ceiling-semantics.md`. (Recorded in §8 and in "Decisions resolved during execution" above.)
- [x] 3.1b The same two measurements on btrfs. (Measured 2026-12-04 on `mercury`, a different, bare-metal 4-thread host: walk ≈ 88.5 ms at 65,536 entries; overshoot 62–199 MiB at 500 ms over six runs, 57–153 MiB at 250 ms, 192–249 MiB at 1 s. 500 ms holds. Recorded in `waking-resource-ceiling-semantics.md` §8.)
- [x] 3.2 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`: architecture checks, fmt, pedantic Clippy with warnings denied, the workspace tests, and the coverage gate, all passing. Run `cargo clean` after. (Passed 2026-12-04, `GIWRI_REQUIRE_SANDBOX=1`, GATE-EXIT 0. `packaged_helper.rs` skips with `helper-protocol-mismatch`: the installed /usr/lib/giwri helper speaks protocol 8.)
