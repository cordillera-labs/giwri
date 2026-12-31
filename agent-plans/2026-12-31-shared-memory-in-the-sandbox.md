# Plan: Give Each Sandboxed Step Its Own Shared Memory

**Date:** 2026-12-31
**Status:** In Progress
**Scope:** A sandboxed Waking has no `/dev/shm`, so POSIX semaphores and shared memory fail in it. Each one gets a private, size-bounded, in-memory `/dev/shm` of 64 MiB, and a command Summon may author another size. The bound is a member of `EffectiveResourceCeilings`: enforced by the kernel, recorded on the Waking, and part of the exact-reuse key.
**Consumes:** `docs/waking-resource-ceiling-semantics.md` §§4, 5, 8, 9; `docs/execution-sandbox-isolation.md`; `docs/authored-surface-schema.md` (`scratch`, whose shape the new key follows); `docs/persistence-schema-freeze-requirements.md`; `agent-plans/2026-12-03-disk-backed-waking-scratch.md`
**Owner decision (2026-12-31):** present by default at 64 MiB, with a per-Summon setting.
**Does not implement:** a memory ceiling for the Waking; any other addition to `/dev`; memory shared between Wakings; a change to where `/tmp` and the home live, or to the unsandboxed backend.

## 1. What is wrong

Measured 2026-12-31 in a sandboxed `python:3.12-slim`. `/dev` holds `null`, `zero`, `full`, `random` and `urandom`, and the payload may create nothing beside them.

| Works | Fails with `ENOENT` |
|---|---|
| `pytest-xdist` | `multiprocessing.Pool`, `.Lock`, `.pool.ThreadPool` |
| `ThreadPoolExecutor` | `ProcessPoolExecutor` |
| `Process` with a `Pipe` | `shared_memory.SharedMemory` |

No Ritual can work around it: a scope under `/dev` is refused. The narrow grant on `/dev` is deliberate, since it stops a payload growing the root tmpfs. No document decides against `/dev/shm`; its absence was never considered.

## 2. Decisions

- **A tmpfs of its own at `/dev/shm`**, mode `1777`, `nosuid,nodev,noexec`, mounted through the helper's existing `mount_bounded_tmpfs`, which reads the bound back and refuses if the kernel did not take it. It is private to the Waking and goes with its mount namespace. Landlock grants the payload that directory and still nothing else new under `/dev`.
- **64 MiB by default**, `DEFAULT_SHARED_MEMORY_BYTES`, which is Docker's default. Pages are used only as they are written. The entry bound is an engine constant, never authored, as it is for `scratch`; 4,096. Measured: a 64-process pool holds no name once it is running, and each shared memory object holds one.
- **In memory, unlike `/tmp`.** `/tmp` moved to disk so that parallel Wakings would not each pin up to 1 GiB. This surface pins at most 64 MiB unless its author asks for more. Backing it with the disk scratch directory would need no new ceiling, but would write shared memory back to disk, weaken `enforced` to `monitored`, and fail outright on older images. Measured on ext4: a C library of version 2.31 refuses every semaphore with `ENOSYS`, where 2.41 works.
- **The key is `shared_memory` on a command Summon**, for example `shared_memory = "1GiB"`, in the grammar of `scratch`: a positive count of `B`, `KiB`, `MiB` or `GiB`. A boundary Summon refuses it. There is no way to turn the surface off, because that grammar has no zero and nothing needs one yet.
- **It is a ceiling.** `EffectiveResourceCeilings` gains `shared_memory_bytes`, `shared_memory_entries` and `shared_memory_status`: `enforced` when sandboxed, `not_established` when not, since an unsandboxed payload sees the host's own.
- **Past the bound** a write is refused with `ENOSPC`, and touching a mapped page the tmpfs cannot supply raises `SIGBUS`. GIWRI cannot see that the bound was the cause, so it adds no detail code and claims none. The documents name both symptoms and the key that raises the bound.

### Recorded history

- `giwri_schema` stays `0.6.0`: the key is optional, and is in the normalized Ritual only when authored, so existing definitions keep their identity.
- `WAKING_RECORD_SCHEMA` does not move. The three members are written together and read as absent together; absent means the Waking had no `/dev/shm`, which is true of every older body. Some but not all is refused.
- `REUSE_KEY_LAYOUT` goes from 6 to 7, because a payload can see the difference. **No result recorded before this release is reused after it**; such steps run once more.
- The effective configuration a run pins records the new defaults. This was missed when the plan was written and found on implementation: that snapshot is compared byte for byte on resume, so one without them must encode back to itself. Such a run resumes, and its remaining Wakings get a `/dev/shm`.
- The helper's `PROTOCOL_VERSION` goes from 10 to 11, and `SetupStep` gains `shared-memory`.

This belongs in 0.3.0, not a 0.2 patch, because of the reuse change.

## 3. Implementation

### Step 1: Tests first

Kernel specimens, through the real helper:

- [x] A payload opens a named semaphore and a shared memory object. It uses the host's `python3`, and a host without one fails in CI rather than skipping
- [x] `/dev/shm` is a tmpfs, mode `1777`, `nosuid,nodev,noexec`, of the size asked for
- [x] One write past the bytes and one name past the entries give `ENOSPC`; touching a mapped page past the bound gives `SIGBUS`
- [x] Two Wakings at once do not see each other's objects, neither sees the host's, and nothing is left afterwards
- [x] A payload still cannot create anything else under `/dev`, and one with `identity = "root"` cannot remount `/dev/shm` larger
- [x] An image that ships its own `dev/shm` gets GIWRI's
- [x] A mount the kernel refuses, or whose bound it ignores, is reported at `shared-memory`, before the payload starts
- [x] Measured, and written into §2: the entries a large process pool needs, and what an older C library does with a `/dev/shm` that is not a tmpfs

Grammar, records and CLI:

- [x] `shared_memory` parses as `scratch` does, with located errors; a boundary Summon refuses it; a Ritual without it normalizes to the same bytes as before
- [x] The default and an authored value reach the ceilings, with each backend's status
- [x] A Waking body from before this change decodes and encodes to the same bytes; a body with only some of the members is refused
- [x] The reuse key changes with the size, and its pinned layout is 7
- [x] A helper request round-trips the bound, and one without it is refused
- [x] A pinned configuration from before this change reads as itself; one stating half the defaults is refused
- [x] `giwri why waking` shows the ceiling, and says so for a Waking that had none

### Step 2: The sandbox

- [x] The bound in `SandboxSpec` and in the helper protocol, version 11
- [x] `mount_bounded_tmpfs` takes mount flags; the helper mounts `/dev/shm` after the device nodes and before the pivot
- [x] The Landlock rule, and the `shared-memory` setup step

### Step 3: The ceiling

- [x] The two dimensions, their mechanism and their defaults in `resource_ceilings.rs`
- [x] The envelope members and their decoding; `REUSE_KEY_LAYOUT` 7

### Step 4: The authored key and what is shown

- [x] `shared_memory` through the vocabulary, grammar, normalization and Activation plan
- [x] `giwri why waking`, in text and JSON

### Step 5: Documents

- [x] `execution-sandbox-isolation.md`: the facility, the `/dev` grant, the setup order, and that the root tmpfs is no longer the only bounded one
- [x] `waking-resource-ceiling-semantics.md` §§5, 8, 9: the dimension, its mechanism, both symptoms, and why this one is in memory
- [x] `authored-surface-schema.md`, `waking-host-filesystem-boundary.md`, `persistence-schema-freeze-requirements.md`, and the rows in `architecture-test-contract-assessment.md`
- [x] `using-giwri.md`: one sentence on when to raise it
- [x] `CHANGELOG.md` under 0.3.0, including that earlier results are not reused

### Step 6: Validation

- [x] The measurement in §1 again: every row works
- [x] A step with `shared_memory = "256MiB"` writes 200 MiB there; the same step without it fails
- [x] A run started and interrupted on the published 0.2.0 resumes on this build, and `why waking` tells its two attempts apart
- [ ] Architecture checks, formatting, pedantic Clippy, the workspace tests and the coverage gate
