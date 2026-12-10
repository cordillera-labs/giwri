# Plan: Reusable cache mount binding

**Date:** 2026-12-08
**Status:** Not Started
**Scope:** Add a `cache` binding: a named, project-local, persistent directory under `.giwri/cache/<name>` that a Summon sees as a private copy-on-write view and that is republished as a new generation when the Summon exits normally. Cache state is shared and persistent but deliberately outside the CAS, Capture, and the result graph. The CLI tool that uses the cache (Cargo, a package manager, `sccache`) stays responsible for choosing valid entries from it.

**Consumes:** [`docs/storage-and-execution-view-semantics.md`](../docs/storage-and-execution-view-semantics.md); [`docs/waking-host-filesystem-boundary.md`](../docs/waking-host-filesystem-boundary.md); [`docs/execution-sandbox-isolation.md`](../docs/execution-sandbox-isolation.md); [`docs/authored-surface-schema.md`](../docs/authored-surface-schema.md); the exact-reuse decisions; the sandbox helper's existing mount setup.

**Unblocks:** warm dependency and build caches in implementation Rituals, such as `examples/real-codex/implement.ritual.toml`, across recurrence visits and separate invocations.

**Does not implement:** cache entries in the CAS; cache contents in provenance or the exact-reuse key; cross-project or machine-wide caches; automatic size- or age-based eviction; remote caches; Cargo-specific integration; a cache under the project root.

## Position

A cache is a middle ground between immutable history and ephemeral scratch.

- **If an author needs exact provenance,** they put the build state in the CAS as an ordinary output. That costs storage, and it complicates reclamation.
- **If they need nothing to persist,** they use `scratch`.
- **A cache** is persistent shared state that GIWRI does not interpret. GIWRI promises only three things:
  - isolation while a Summon runs;
  - a clean hand-off when it exits;
  - safe deletion at any time.

  Whether an entry is valid is the tool's business.

Correctness therefore rests on the tool. A tool that cannot tolerate stale or foreign entries in its cache directory should not be given one. GIWRI's own rule still holds: the shared generation is immutable while mounted, the Summon's writes are private, and access is granted only through the declaration.

## Design

### Authored surface

`cache` is a new binding kind, alongside `scratch`:

```toml
binding = [
  { kind = "create", path = "/out/" },
  { kind = "cache", name = "cargo-target", path = "/cache/target" },
]
```

- `name` is a project-local identifier, validated like other authored names. It selects `.giwri/cache/<name>`.
- Two Summons that name the same cache share it, even across different Rituals in one project.
- No access modes, quotas, or compatibility classes in this slice.
- The binding enters the normalized definition like any binding. The surface stays `0.6.0`, because existing documents normalize unchanged.

### On-disk layout

```text
.giwri/cache/<name>/
  current -> gen-<uuidv7>      # symlink, replaced atomically
  gen-<uuidv7>/                # immutable once current; shared by hardlinks
  waking-<id>/{upper,work}/    # one per running Summon, same filesystem
```

- `.giwri/` is already engine-reserved, so Capture never sees caches.
- `upper/` and `work/` must be on the same filesystem as the generations, so that publish is rename-only.

### Waking lifecycle

1. **Resolve.** Read `current`. If it is missing, create an empty generation. Hold a use mark on that generation for the Waking's lifetime: a file under the generation, or a lock the prune command can test.
2. **Mount.** Create an overlay mount at the binding path:
   - the resolved generation is the read-only lower layer;
   - the Waking's `upper/` takes all writes.

   The generation never changes while mounted, as overlayfs requires.
3. **Publish on normal exit,** meaning any exit code, including test failures, because a failed test still leaves a good compile cache:
   1. Hardlink-copy the *current* generation (which may be newer than the one mounted) into a new `gen-<uuidv7>/`. This copies directory entries only.
   2. Apply `upper/` to it by rename:
      - a new or changed file replaces the entry;
      - an overlay whiteout deletes it;
      - an opaque directory replaces the whole subtree.
   3. Atomically repoint `current` with a rename of a temporary symlink.
4. **Discard** `upper/` on timeout, a kill signal, a sandbox fault, or an engine crash.
5. **Release** the use mark and remove `waking-<id>/`.

Hardlink sharing is safe because no file in a generation is ever written in place:

- overlayfs copies a file up to `upper/` before modifying it;
- publish replaces entries by rename.

### Concurrency and crashes

- **Parallel readers** each mount whichever generation was current when they started.
- **Parallel publishers** each build their own generation from the then-current one. The last to repoint `current` wins, and the other Summon's writes are dropped. That is acceptable for a cache, and it takes no lock.
- **A crash before the swap** leaves an orphan `gen-*` or `waking-*` directory. It never leaves a partial `current`.
- **A crash after the swap** leaves a complete generation.

### Retention and observability

`giwri cache list` reports, for each cache:
- its name and size;
- its generation count;
- whether it is in use.

`giwri cache prune [<name>]` removes:
- generations that are neither `current` nor in use;
- `waking-*` directories with no live owner.

`giwri cache clear <name>` removes the whole cache. Any later Summon starts empty.

None of these touch the CAS or history, and `giwri reclaim` is unchanged.

### Provenance and exact reuse

- The Waking records the cache name and the generation it mounted as a local diagnostic, not as an authoritative fact.
- Cache contents and generations are not part of the exact-reuse key.
- An exactly reused Summon does not run, so it does not publish.

## Open question carried into Step 1

Source files materialized into an execution view get fresh modification times, because timestamps are outside tree identity. Cargo decides whether workspace crates are fresh by comparing timestamps, so a warm `target/` cache may rebuild every workspace crate and reuse only dependencies.

Do **not** materialize files with a fixed timestamp. Cargo would then treat changed sources as older than their outputs, which silently produces stale builds.

The measurement decides which cache the example Ritual uses:
- a `target/` cache;
- an `sccache` cache, which matches on file content;
- a registry-only `CARGO_HOME` cache.

The binding is the same in every case.

## Implementation checklist

### 1. Measure and confirm mechanisms

- [ ] Run the `build_test` Summon of `examples/real-codex/implement.ritual.toml` twice with a manually persisted target directory, and twice with `sccache` (`RUSTC_WRAPPER`, `CARGO_INCREMENTAL=0`). Record cold and warm wall time, and which crates rebuilt. Do not change the example Ritual yet.
- [ ] Confirm that the sandbox helper can create an overlay mount inside its user namespace on the supported kernels, and that overlayfs whiteout and opaque-directory markers can be read from `upper/` without privilege. If not, record the fallback: a hardlink-copied private generation as the Waking's view.

### 2. Tests first (red)

- [ ] Grammar:
  - a `cache` binding parses and normalizes;
  - an invalid or duplicate name, a missing path, or an overlapping binding path is refused with a typed error;
  - existing documents normalize unchanged.
- [ ] Cache store:
  - the first resolve creates an empty generation;
  - publish applies new, changed, deleted and opaque-directory entries;
  - publish builds from the newest `current`, not the mounted generation;
  - `current` swaps atomically;
  - two concurrent publishers both produce a complete generation, and `current` names one of them.
- [ ] Crash and recovery:
  - an interruption after the generation build but before the swap leaves `current` unchanged, and prune removes the orphan;
  - an abandoned `waking-*` directory is pruned only when its owner is gone.
- [ ] Use protection: prune never removes a generation that is mounted or current.
- [ ] Waking:
  - writes are invisible to a concurrently running Summon on the same cache;
  - a normal exit (zero and non-zero) publishes;
  - timeout, kill and sandbox failure discard;
  - the cache path does not alias any host path outside `.giwri/cache/<name>`.
- [ ] Exact reuse:
  - a Summon differing only in cache contents is still an exact-reuse hit;
  - a reused Summon does not publish.
- [ ] CLI: `cache list`, `prune` and `clear` output and error codes.

### 3. Implement (green)

- [ ] Add the grammar binding kind and its normalization.
- [ ] Add the cache store (resolve, use marks, generation build, publish, prune), using the existing UUIDv7 and atomic-rename primitives.
- [ ] Add overlay setup in the sandbox helper, and wire publish and discard into Waking terminal paths.
- [ ] Add the `giwri cache list|prune|clear` commands.

### 4. Document and dogfood

- [ ] Add `cache` to `docs/authored-surface-schema.md` and the binding section of `docs/storage-and-execution-view-semantics.md`. Update `docs/waking-host-filesystem-boundary.md` to name the cache as a declared, engine-owned path, not a raw host bind.
- [ ] Update `examples/real-codex/implement.ritual.toml` to bind whichever cache Step 1 showed is effective. Record the warm-visit time.

### 5. Validate

- [ ] Run `scripts/check.sh`, `scripts/portable-check.sh` and `scripts/dylint.sh`.
- [ ] Run `cargo fmt --check` and pedantic Clippy with warnings denied.
- [ ] Run the full workspace tests, with sandbox conformance under `GIWRI_REQUIRE_SANDBOX`.
- [ ] Meet the `scripts/coverage.sh` gate, then run `cargo clean`.
