# Plan: Read a project's history while a run is active

**Date:** 2026-12-26
**Status:** In Progress
**Scope:** `giwri why` and `giwri status` (with `list runs`) read the recorded history from an in-memory copy of the registry file, taken between two writes, instead of through redb's exclusive handle. A run holds that handle for its whole life, so today both commands are refused while anything runs. Writers keep the exclusive handle and its refusal unchanged. Each individual write is bracketed by a short advisory lock that readers wait on. Reading is read-only in fact: it creates, repairs and changes nothing in the project.

**Does not implement:** concurrent writers, or any change to the exclusive handle; a shared or service-backed registry (see `FUTURE_SCALING_CONCERNS.md`, "RecordRegistry Topology"); extra locking against a concurrent reclaim; snapshot reads for any command other than `why`, `status` and `list runs`; an incremental or cached copy.

## Design

**Writers.** Every write-mode open of `.giwri/store/registry.giwri` uses one redb `StorageBackend`, `BetweenWrites` in `durable_registry.rs`. That covers `DurableRecordRegistry::create` and `observed_by`, and `DurableContentIndex::create` and `open_existing`. `DurableRecordRegistry::open_existing` is removed: `runs` was its only user. The backend wraps redb's `FileBackend`, so the exclusive lock and its "held elsewhere" refusal are exactly as before. It holds an advisory lock on `.giwri/store/registry.lock` around each single `write` and `set_len`. The lock is never held across a backend transaction or an fsync, and it is released even when the write fails. An in-process mutex covers the same span: flock-style locks are per descriptor, and threads share one descriptor.

**Readers.** `RegistrySnapshot::read` takes the lock exclusively, copies the registry's bytes, releases the lock, and opens the copy with redb over `InMemoryBackend`. It never opens the live file with redb, and never touches redb's own lock. Writers last wrote a whole page, so the copy is a file as it stands after a completed write. redb's crash recovery then shows every finalized group whole and nothing staged, which is exactly the state a power loss at that moment would leave. An absent registry is an empty history and is not created.

**Reader type.** `RegistrySnapshot`, the read-only `RecordRegistry` that instance recovery already used, moved from `giwri-engine` into `giwri-store`. The lore `why` path cannot depend on the engine. The type cannot write: `begin` is refused, and so are its transaction's `admit` and `finalize`. Rows are decoded by the registry's own `admissions` function, the same one `enumerate` uses, so a damaged row is refused at the same location.

**Use.**
- `Recorded::read` in `why_execution_command.rs` uses the snapshot.
- The `why` Ritual-history path does too, through `LoreStore::read_history`, which replaces `open_read_only`.
- So does `runs` in `project_overview.rs`.
- Object stores are opened with `LocalObjectStore::open_existing`, never created.
- All other commands keep the exclusive handle.

**Wording.** A Waking with no result may still be running, so `why` no longer says it died with the engine. It now says "no result is recorded yet", and `why activation` says that the attempt may still be running.

## Choices that differ from, or add to, the brief

- **The snapshot type moved to `giwri-store`.** The lore `why` path needs it, and `giwri-lore` cannot depend on the engine.
- **Writers create the lock file before they open the registry.** That lets a reader tell a registry no writer of this build has opened: it has no lock file. Such a registry is copied without the lock. The copy is kept only if the lock file is still absent afterwards; otherwise the reader takes it again under the lock. A reader never creates the lock file.
- **A copy can be refused while a brand-new registry is being initialized.** A file redb has not finished laying out has no valid header. The reader refuses it with the ordinary located "unreadable" error, just as for a concurrent reclaim.
- **redb has no `open_with_backend`.** Write-mode opens therefore use `create_with_backend`, which opens an existing database unchanged and lays out an empty file. `DurableContentIndex::open_existing` used to refuse an existing empty registry file; it now initializes it. A reader never does this, because it opens only its own in-memory copy.
- **`runs` no longer opens the object store.** It lists identities only and reads no record body.
- **`why` in a project with no object layout.** With an empty registry, it answers from an empty history rather than creating the store, which is the behavior tests used to expect. With a non-empty registry, it refuses at the object store as unreadable and repairs nothing.
- **Test-only dependency.** `giwri-store` gains `nix` as a dev-dependency. A FIFO makes the copy-again path of a reader deterministic to test.

## Implementation checklist

### 1. Tests first

- [x] Store: a snapshot taken while a `DurableRecordRegistry` is open sees every finalized group and no staged group, and a second `create` of either role is still refused with `REGISTRY_HELD_ELSEWHERE`.
- [x] Store: repeated snapshots taken while another thread finalizes three-record groups always open, and always show each group whole or absent.
- [x] Store: an absent registry reads as empty, and nothing is created.
- [x] Store: a reader leaves the registry's bytes, the lock file's bytes and its modification time unchanged, both while the registry is held and while it is not.
- [x] Store: a registry without a lock file is read without one being made, and a writer that starts during that copy makes the reader copy again.
- [x] Store: a damaged row, a corrupt file, a directory at the registry path, and a file at the store path each give a located refusal.
- [x] Store: a refused write still releases the lock file.
- [x] Store: the snapshot reads only its admissions and refuses every write (moved from the engine).
- [x] CLI: `why` for an execution, `why` for Ritual history, and `status` / `list runs` all answer while another handle holds the registry, and their answers once it is released are the same.
- [x] CLI: `why` in a project with no engine state creates nothing. A non-empty history without its object layout is refused and not repaired.
- [x] CLI: the no-fragment statements say "no result is recorded yet", and never "died" or "lost".

### 2. Writers

- [x] Add `BetweenWrites` and `opened_metadata`, and route every write-mode open of the registry and the content index through them.

### 3. Readers

- [x] Add `admissions_between_writes` and the `admissions` decoder, which `enumerate` shares.
- [x] Move `RegistrySnapshot` into `giwri-store` and add `RegistrySnapshot::read`.
- [x] Use it in `Recorded::read`, in `LoreStore::read_history` and in `runs`.
- [x] Change the `why` wording.

### 4. Documents

- [x] Module documentation in `durable_registry.rs`.
- [x] "RecordRegistry Topology" in `FUTURE_SCALING_CONCERNS.md`.
- [x] `docs/control-execution-semantics.md` (the `why` wording) and the layout in `docs/technical-spec.md` (`registry.lock`).

### 5. Validation

- [ ] `scripts/check.sh`: architecture and rules checks, formatting, pedantic Clippy with warnings denied, and the complete workspace test suite.
- [ ] `scripts/coverage.sh`: 100% lines and functions, and the documented region threshold.
