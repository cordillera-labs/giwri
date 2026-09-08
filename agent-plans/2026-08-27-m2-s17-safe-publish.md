# Plan: Safe (create-only) Publish — the one egress path out of immutable GIWRI state

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Add `giwri-engine`'s Publish boundary: a single create-only egress operation that materializes a preserved tree onto an external mutable filesystem, refuses every collision before touching anything, and records one `PublishAttempt` whose outcome states what actually happened. Adds the `PublishAttempt` digest domain, reuses the materialization cache for content, and extracts the existing alias walk so the no-alias law has one implementation.

**Consumes:** `capture_walk` / `materialization_cache` / `record_encoding` (S9), CAS + tree store + record registry (S7), `execution_view`'s alias walk (S10).
**Unblocks:** S16's CLI `publish` surface.
**Does not implement:** merge Publish (§13.2), force Publish (§13.3), destination preservation/displacement, three-way merge, Git-branch destinations, the built-in Publish graph node (§17), and any CLI command.

## §13.1 reading this plan implements

> Default/safe Publish may create destination paths that do not exist but must not overwrite or delete existing destination content. If required paths collide, the operation fails without mutating conflicting state.

Read together with §18 ("If process/system failure leaves the external effect outcome uncertain, GIWRI must record that ambiguity rather than pretending exactly-once external mutation"):

1. **All-or-nothing pre-flight.** The whole plan is computed and every destination path inspected *before* the first byte is written. Any collision refuses the attempt with nothing created.
2. **Coexistence, not merge.** §13 says safe Publish suits "outputs intended to coexist with existing project content", so an existing *directory* where the plan needs a directory is not a collision — the attempt adds entries beside what is already there. Every other overlap is: a file, a symlink, or any non-directory where a directory is needed, and anything at all where a leaf is needed.
3. **Exclusive creation.** Check-then-write is not atomic against a concurrent external writer, so creation itself is exclusive (`create_new`, `create_dir`, `symlink`) rather than trusting the pre-flight answer.
4. **Truthful partial on race.** When exclusive creation loses a race after the pre-flight passed, the attempt stops. It does **not** roll back: undoing would mean deleting, and safe Publish may never delete — nor can it distinguish its own bytes from the racer's. The outcome is `partial { created, refusal }`, naming exactly the paths this attempt brought into existence.

## Implementation checklist

### 1. Tests first (red)

- [x] `docs/state-transition-and-dataflow-semantics.md` §20 case 16: a collision refuses without mutating the destination — fixture the destination, walk-and-digest it before, attempt, walk-and-digest after, compare.
- [x] §20 case 23: a refused/partial Publish leaves the immutable source loadable and byte-identical; re-load and re-digest the source tree after.
- [x] §16: one source, three destinations, three distinct `PublishAttempt` identities, one `source` digest in all three bodies.
- [x] §20 case 16 companion — Record vs Publish distinguishable: a Capture records no `PublishAttempt`; only invoking Publish creates one.
- [x] Mid-publish refusal: the pre-flight clears a pre-existing destination directory as coexistence, that directory then refuses new entries, and the attempt reports `partial` naming only its own creations with the pre-existing bytes untouched. A pre-created *file* deep in the plan cannot produce this outcome — the pre-flight catches it and refuses all-or-nothing — so the lost-race path is proven at the exclusive-creation primitives directly, which is the only place a race is stageable.
- [x] Storage §17 case 17: an alias walk over the published output finds nothing resolving into the engine-private root and no shared inode.
- [x] Executable-bit and symlink fidelity, including a dangling and an absolute target written verbatim.
- [x] Publish into a non-existent destination parent creates it (§13.1 "may create destination paths that do not exist").
- [x] Preserve-before-Record under interruption: a registry failpoint leaves no authoritative attempt and only reclaimable residue.
- [x] Record body pinned to exact canonical bytes for each of the three outcomes.

### 2. Digest domain

- [x] Add `DigestDomain::PublishAttempt` with its keyword, derivation context, `ALL` entry, and the closed-set test case.

### 3. Alias walk, one implementation

- [x] Extract `ExecutionView::aliases`' body into a crate-visible `aliases_beneath(root, engine_root)` and have the method call it, so Publish's no-alias proof reuses the walk rather than restating it.

### 4. `crates/giwri-engine/src/publish.rs`

- [x] Plan the egress: load the source tree recursively into an ordered parents-before-children plan of directories, files (with the executable bit), and symlinks.
- [x] Pre-flight every planned path plus the destination's own missing ancestors, collecting collisions.
- [x] Apply exclusively, recording created paths as they come into existence.
- [x] `PublishAttempt` record, `PublishOutcome`, `PublishFailure`, and `publish_safe`, with Preserve-before-Record ordering.
- [x] Export from `lib.rs` for S16.

### 5. DEFERRED.md

- [x] Record merge Publish, force Publish, and the built-in Publish node as deferred with their prerequisites.

### 6. Validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace`, `scripts/coverage.sh`.
