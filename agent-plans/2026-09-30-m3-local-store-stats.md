# Plan: read-only local CAS store statistics

**Date:** 2026-09-30
**Status:** PR #139 open, stacked on PR #138
**Scope:** Add a read-only `giwri store stats` command that reports the current local CAS object count and retained payload-byte total. It uses the already-complete local object inventory and never creates engine state to answer an empty-store query.
**Consumes:** M3 storage telemetry direction in `docs/roadmap.md`; the ephemeral per-Preserve observer in PR #138; `LocalObjectStore::stored_identities` and the optional `EnumeratesContent` capability.
**Does not implement:** physical I/O or allocated-block accounting, persisted measurement records, remote/backend-wide inventory guarantees, reclamation/deletion, or the separate typed-reference/hash-index reclamation design.

## Product and architecture contract

- `objects` and `retained_payload_bytes` describe the current local CAS inventory, not bytes written over time, filesystem allocation, or disk blocks freed.
- Existing complete enumeration is an optional capability; do not add a listing requirement to `PhysicalObjectStore`.
- The command is read-only. A project with no existing object layout reports an empty inventory without creating `.giwri`, indexes, registries, or CAS directories.
- An incomplete/unreadable inventory or an object whose size cannot be read is an error, never a partial total.
- Enumeration plus per-object stats are not a transactional snapshot; concurrent insertions may be reflected by a later query, and an enumerated object that disappears makes collection fail.
- Results are computed on demand and are not persisted in CAS or provenance.

## Implementation checklist

### Phase 1 — Write the behavior tests first

- [x] Test exact object count and retained payload-byte totals for empty, unique, and duplicate-preserve inventories.
- [x] Test read-only open and empty result without creating project or engine-store paths.
- [x] Test malformed/unreadable inventory and stat failures fail closed rather than returning a partial answer.
- [x] Test `giwri store stats` parsing, human output, and the stable machine envelope.

### Phase 2 — Implement the smallest local-only API and command

- [x] Add a read-only way to open an existing local object layout without creating or syncing it; distinguish absent from malformed/unreadable state.
- [x] Add a typed local-inventory aggregate that uses `EnumeratesContent` and `PhysicalObjectStore::stat`, without widening `PhysicalObjectStore`.
- [x] Add `giwri store stats` dispatch for an anchored project and render object count plus retained payload bytes; keep absent-store behavior side-effect free.
- [x] Document that retained payload bytes are neither physical write traffic nor allocated disk space, and that the query is not a transactional snapshot.

### Phase 3 — Validate and record

- [x] Run focused crate/CLI tests, formatting, workspace clippy/tests, and the repository coverage gate.
- [x] Review the diff for accidental state creation, partial-result reporting, and unsupported physical-byte claims.
- [x] Build and smoke-test the actual CLI binary against an initialized empty project.
- [x] Commit and open a follow-on PR.
