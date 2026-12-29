# Plan: Reusable cache mount binding

**Date:** 2026-12-08
**Status:** Complete
**Scope:** Add a `cache` binding: a named, persistent directory under `.giwri/cache/<name>` that a Summon sees as a private copy-on-write view and that is republished as a new generation when the Summon exits normally. Cache state is shared and persistent but deliberately outside the CAS, Capture, and the result graph. The CLI tool that uses the cache (Cargo, a package manager, `sccache`) stays responsible for choosing valid entries from it.

**Consumes:** [`docs/storage-and-execution-view-semantics.md`](../docs/storage-and-execution-view-semantics.md); [`docs/waking-host-filesystem-boundary.md`](../docs/waking-host-filesystem-boundary.md); [`docs/execution-sandbox-isolation.md`](../docs/execution-sandbox-isolation.md); [`docs/authored-surface-schema.md`](../docs/authored-surface-schema.md); [`docs/crash-and-power-loss-durability-contract.md`](../docs/crash-and-power-loss-durability-contract.md); the exact-reuse decisions; the sandbox helper's existing mount setup.

**Unblocks:** warm dependency and build caches in implementation Rituals, such as `examples/real-codex/implement.ritual.toml`, across recurrence visits and separate invocations.

**Does not implement:** cache entries in the CAS; cache contents in provenance or the exact-reuse key; cross-project or machine-wide caches; automatic size- or age-based eviction; remote caches; Cargo-specific integration; a cache anywhere in the project tree outside the engine-reserved `.giwri/`; a writable fallback for hosts without overlay support.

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

- `name` is a project-local identifier with its own type, `CacheName`. It keeps the authored-name charset, and additionally refuses `/`, `.` and `..`, so it is always exactly one path component. It selects `.giwri/cache/<name>`.
- Two Summons that name the same cache share it, even across different Rituals in one project.
- No access modes, quotas, or compatibility classes in this slice.
- A cache path may not equal, contain, or lie inside any other binding path, including another cache, in this slice. Nesting is refused with a typed error. The existing nested-scope rules for other binding kinds are unchanged.
- The binding enters the normalized definition like any binding. The surface stays `0.6.0`, because existing documents normalize unchanged.
- The declared cache contract (kind, name, path) is visible to the process. It therefore participates in the composed execution envelope and the exact-reuse key like any other binding. Cache *contents* and generation identities are deliberately excluded. If adding the binding changes the reuse-key layout, the step that adds it states the layout or version consequence.

### On-disk layout

```text
.giwri/cache/<name>/
  current -> gen-<uuidv7>      # symlink, replaced atomically
  gen-<uuidv7>/                # immutable once built; shared by hardlinks
  waking-<id>/{upper,work}/    # one per running Summon, same filesystem
  trash/                       # generations and Waking dirs awaiting deletion
```

- `.giwri/` is already engine-reserved, so Capture never sees caches.
- `upper/` and `work/` must be on the same filesystem as the generations, so that publish is rename-only.

### Claims, prune and clear

Every generation directory carries an advisory lock file.

**Using or building a generation.** A Waking that mounts a generation, and a publisher that builds one, each hold a shared `flock` on it.

**Resolve,** which is how a Waking acquires a generation:
1. Read `current`, open the generation, and take the shared lock.
2. Check that the generation is still at its `gen-*` name and not in `trash/`. If it is not, retry.
3. Create the first generation of a new cache by building it under a temporary name and swapping `current` the same way as a publish. If two Wakings race to create it, the last swap wins. A Waking holding the losing generation still uses it safely.

**Prune and clear** never delete in place:
1. Rename the target into `trash/`. A rename does not change a mounted lower tree.
2. Delete from `trash/` only after taking an exclusive non-blocking `flock`. Skip the entry if the lock is held. The delete grants itself owner search and write permission on each directory before descending into it, because overlayfs leaves `work/work` at mode `000`.

**`clear`** therefore removes `current` and renames every generation nobody holds into `trash/`. A held generation (mounted, or a publisher's base or new build) stays at its name for prune to remove once released. A publisher that swaps after a clear installs a live generation, which is only a newer write. Live mounts keep working, and the next resolve starts empty. _(Revised 2026-12-10 on review: the first version also moved held generations, so a publisher swapping after a clear left `current` naming a trashed generation while reporting `Published`.)_

**A lock holder's crash** releases its `flock`, so ownership needs no separate liveness record. A `waking-*` directory whose lock is free belongs to a dead Waking and is pruned.

### Mount

The sandbox helper creates an overlay mount at the binding path inside the Waking's namespaces:
- the resolved generation is the read-only lower layer;
- the Waking's `upper/` takes all writes.

Mount options:
- mount with exactly `userxattr,redirect_dir=nofollow,metacopy=off,index=off`. `redirect_dir=off` is refused under `userxattr` (see the prerequisite measurement), and `nofollow` neither creates nor follows redirects;
- read the mount's options back from `/proc/self/mountinfo` and refuse it, falling back as below, unless they contain `redirect_dir=nofollow` and contain neither `metacopy=on` nor `index=on`. **[Amended 2026-12-29]** overlayfs omits `redirect_dir` where it equals the module's default, so the rule now reads `userxattr` instead: see `2026-12-29-cache-overlay-check-and-fallback-reporting.md`.

The cache path gets Landlock read-write access like any writable binding, and no other host path becomes reachable through it.

**If the host cannot create the overlay,** the Summon gets an empty private cache directory, its writes are not published, and a diagnostic names the cache and the reason. The helper reports this as a `cache-fallback <name> <reason>` line in its terminal report, ahead of the `outcome` line. The report is a closed line vocabulary, and both ends carry one build fingerprint, so the field needs no protocol version bump. That is the same reasoning by which the request's `runtime` field claimed none. No marker file is used.

**The unsandboxed path** has no mount namespace. It gives the Summon the same empty, unpublished cache directory, with the same diagnostic. It does not refuse the binding. This keeps the cache an optimization. There is never a writable hardlinked view, because writes through a hardlink would change every generation sharing the inode.

### Publish

A Summon is published when it exits normally, with any exit code, including test failures, because a failed test still leaves a good compile cache.

1. **Build the new generation.** Under the shared lock, hardlink-copy the *current* generation, which may be newer than the one mounted, into a temporary `gen-<uuidv7>/`. This copies directory entries only.
2. **Replay `upper/`.** Walk it relative to an open directory without following symlinks, and apply each entry to the new generation:
   - **A regular file, symlink, or directory** replaces the entry by rename. If the entry changed type (for example, a file became a directory), remove the old entry first.
   - **A whiteout** deletes the entry. Both forms count as whiteouts: a 0/0 character device, and a zero-size file carrying the whiteout xattr.
   - **An opaque directory** replaces the whole subtree. The `y` marker counts; the `x` marker is treated as not opaque.
   - **Overlay control xattrs** (`trusted.overlay.*`, `user.overlay.*`) are stripped from everything copied in.
   - **Anything else** discards this publish as a cache miss with a diagnostic, without failing the Summon. That covers other special files, and any redirect or metacopy xattr despite the mount options.
3. **Make it durable.** Call `syncfs` on the cache filesystem.
4. **Swap.** Atomically repoint `current` through the existing primitives:
   - create a temporary symlink;
   - `exchange_within` (`RENAME_EXCHANGE`) swaps it with `current`;
   - the temporary name, which now holds the old link, is removed.

   When no `current` exists yet, `rename_within` (`RENAME_NOREPLACE`) installs it instead, and an `EEXIST` from a racing creator falls through to the exchange. No replacing rename is added. A filesystem without `RENAME_EXCHANGE` discards the publish as a miss.
5. **Make the swap durable.** `fsync` the cache directory.

**Abnormal exits are discarded.** On timeout, kill, or sandbox fault, `upper/` is moved to `trash/` and nothing is published.

**After either outcome,** the Waking releases its lock and moves `waking-<id>/` to `trash/`.

### Concurrency, crashes and power loss

- **Parallel readers** each mount whichever generation was current when they resolved.
- **Parallel publishers** each build their own generation. The last to swap `current` wins, and the other Summon's writes are dropped. That is acceptable for a cache, and it takes no lock beyond the per-generation claims.
- **The commit point is the `current` rename in step 4.**
  - A process crash or power loss before it leaves an orphan generation or Waking directory, which prune removes. `current` is unchanged.
  - Because step 3 synchronizes the generation before the swap and step 5 synchronizes the swap, a power loss after the rename leaves `current` naming a complete generation.
- **An engine crash after the rename** leaves the publish in place. That is not a discard.
- **A missing or unreadable `current` generation is treated as an empty cache** (a miss), never as an execution failure.

### Retention and observability

`giwri cache list` reports, for each cache:
- its name and size;
- its generation count;
- whether it is in use.

`giwri cache prune [<name>]` moves to `trash/`, then deletes when unlocked:
- generations that are neither `current` nor locked;
- `waking-*` directories whose lock is free.

`giwri cache clear <name>` removes `current` and moves every unheld generation to `trash/`. Any later Summon starts empty, unless a publisher already in flight swaps in its newer write.

None of these touch the CAS or history, and `giwri reclaim` is unchanged.

### Provenance

- The Waking records the cache name and the generation it mounted as a local diagnostic, not as an authoritative fact. **[Amended 2026-12-29]** the `WakingResult` records each cache it did *not* publish, and why; the mounted generation stays unrecorded.
- An exactly reused Summon does not run, so it does not publish.

## Prerequisite: measure and confirm (before Step 1)

This is evidence gathering, not implementation. It changes no code and no example Ritual.

- [x] Run the `build_test` Summon of `examples/real-codex/implement.ritual.toml` twice with a manually persisted target directory, and twice with `sccache` (`RUSTC_WRAPPER`, `CARGO_INCREMENTAL=0`).
  - Record cold and warm wall time, and which crates rebuilt.
  - Source files in an execution view get fresh modification times, because timestamps are outside tree identity. A warm `target/` may therefore rebuild every workspace crate. Do **not** materialize files with a fixed timestamp: Cargo would then treat changed sources as older than their outputs and silently produce stale builds.
  - The result picks the cache the example uses in Step 3: a `target/` cache, an `sccache` cache, or a registry-only `CARGO_HOME` cache.
  - **Measured 2026-12-24** on a shared 4-core VM with another session building, so the minutes are rough and the crate counts are exact. Each figure is `cargo build` plus `cargo test --no-run` for the workspace; the tests themselves were not run.

    | Cached | Cold | Unchanged | One file edited in `giwri-engine` | Workspace crates rebuilt, unchanged |
    |---|---|---|---|---|
    | nothing | 18.0 min | 18.2 min | 15.2 min | all |
    | `CARGO_HOME` | 22.6 min | 28.6 min | 26.6 min | all |
    | `target/` | 28.9 min | 11.4 min | 10.3 min | all |
    | `target/`, `CARGO_HOME` and a time-preserving source copy | 21.3 min | 4 s | 5.2 min | none |
    | `sccache` | 26.0 min | 14.5 min | 27.0 min | all |
  - As predicted above, fresh modification times make a warm `target/` rebuild every workspace crate. Keeping a source copy in the cache avoids that without a fixed timestamp: an unchanged file keeps its time, and a changed one gets the present.
  - Source and target must share one cache. Even then, two parallel Wakings can leave one's source beside the other's output, because publication replays the later writes over the newest generation. A small project reproduced this: the next build compiled nothing and produced the wrong program. The example records what was built and distrusts the copy when it differs.
- [x] Confirm that the sandbox helper can mount overlayfs inside its user namespace on the supported kernels with `userxattr`, `redirect_dir=off`, `metacopy=off` and `index=off`. Record which whiteout form appears in `upper/` unprivileged.
  - **Measured 2026-12-10** on the dev VM (Linux 6.8.0-147-generic, ext4, overlay module `redirect_always_follow=Y`), with `unshare -Urm` mapping the caller to root exactly as the helper's stage 1 does.
  - **`redirect_dir=off` is refused** (`EINVAL`) whenever `userxattr` is given, and `userxattr` is mandatory inside a user namespace. Without `userxattr`, every option set fails, because `trusted.*` xattrs are unavailable there. The kernel's `off` is not a mode of its own: it means `follow` when `redirect_always_follow` is set, and the kernel refuses `userxattr` with any redirect mode except `nofollow`.
  - **`redirect_dir=nofollow` is accepted** with `userxattr,metacopy=off,index=off`. It creates no redirects and follows none, which is what the plan meant by `off`. `/proc/self/mountinfo` then reads `redirect_dir=nofollow,uuid=on,userxattr`. `metacopy=off` and `index=off` are the defaults, so mountinfo does not list them. A mount that had them on would list `metacopy=on` or `index=on`, so the read-back check looks for those.
  - **Renaming a lower directory** under `nofollow` returns `EXDEV`. `mv` then copies it up, so `upper/` holds a whole new directory and a whiteout at the old name. It holds no redirect xattr.
  - **Whiteout form, unprivileged:** a 0/0 character device. The xattr whiteout form did not appear.
  - **Opaque directory:** `user.overlay.opaque=y`.
  - **Control xattrs seen in `upper/`:** `user.overlay.origin` on a copied-up file, and `user.overlay.impure` plus `user.overlay.uuid` on the upper root.
  - **Workdir residue:** overlayfs leaves `work/work` at mode `000`. A recursive delete cannot descend into it until it is chmod-ed, so trash deletion has to grant itself search permission first.
  - **Resolved:** the owner accepted `redirect_dir=nofollow` (see Mount).

## Resolved findings (2026-12-10)

1. **`.giwri/cache/` was already occupied by the materialization cache** (`CACHE_DIRECTORY = "cache"`, with `expanded/` and `incoming/` inside it).
   - **Owner decision:** the materialization cache moves to `.giwri/materialized/`, keeping `expanded/` and `incoming/`. Binding caches keep `.giwri/cache/<name>`.
   - No migration code. The materialization cache is disposable and the project is pre-release, so an existing checkout removes its `.giwri/cache/expanded` and `.giwri/cache/incoming` by hand, once.
   - `giwri cache list|prune|clear` report a directory under `.giwri/cache/` without the expected layout as **malformed**. They never treat it as a valid cache, and never crash on it.
2. **`redirect_dir=off` cannot be mounted under `userxattr`.** The owner accepted `redirect_dir=nofollow` with a mountinfo read-back (see Mount).

## Implementation checklist

### 1. Tests first (red)

- [x] **Materialization cache location:** the cache root is `.giwri/materialized/`, and nothing the engine writes lands under `.giwri/cache/` except binding caches.
- [x] **Grammar:**
  - a `cache` binding parses and normalizes;
  - an invalid or duplicate name, a missing path, or a cache path that equals, contains, or lies inside another binding path is refused with a typed error;
  - existing documents normalize unchanged.
- [x] **Envelope and reuse key:**
  - the declared cache contract appears in the composed execution envelope and the reuse key;
  - two otherwise identical, eligible sources that differ only in cache contents produce the same key and a reuse hit;
  - a reused Summon does not publish.
- [x] **Publish replay:**
  - new, changed, and deleted files;
  - both whiteout forms;
  - an opaque `y` directory, with `x` treated as not opaque;
  - a file replaced by a directory, and a directory replaced by a file or symlink;
  - a symlink in `upper/` pointing outside the generation is copied as a link and never followed;
  - overlay control xattrs are stripped;
  - an unsupported entry or a redirect or metacopy xattr discards the publish as a miss.
- [x] **Generation immutability:**
  - writes, truncation, chmod, and xattr changes inside a Waking never change any existing generation;
  - a publish builds from the newest `current`, not the mounted generation.
- [x] **Claims and interleavings,** with deterministic hooks:
  - resolve versus prune, where prune never deletes a generation between a read of `current` and the claim;
  - publish build versus prune;
  - clear versus a mounted reader and versus an in-progress publisher, where both keep an unchanged lower tree;
  - two Wakings creating the first generation;
  - two concurrent publishers, where both build complete generations and `current` names one.
- [x] **Crash and power-loss ordering:**
  - a publisher that dies during the build or before the swap leaves `current` unchanged, and prune removes the orphan;
  - the swap is preceded by `syncfs` and followed by a directory `fsync`, asserted through an injectable sync hook;
  - a `current` that names a missing generation resolves as empty;
  - an abandoned `waking-*` directory is pruned only when its lock is free.
- [x] **Waking and sandbox:**
  - a concurrent Summon on the same cache does not see this Waking's writes;
  - a normal exit (zero and non-zero) publishes;
  - timeout, kill, and sandbox failure discard;
  - Landlock grants the cache path, and the cache path does not alias any host path outside `.giwri/cache/<name>`;
  - without overlay support, the Summon gets an empty cache, its writes are not published, and a diagnostic is emitted;
  - the unsandboxed execution path gives the Summon an empty, unpublished cache with a diagnostic, and does not refuse it.
- [x] **CLI:** `cache list`, `prune` and `clear` output and error codes. A directory under `.giwri/cache/` without the expected layout is reported as malformed, not listed as a cache and not a crash.
- [x] Confirmed red 2026-12-10 with `cargo check --workspace --tests --keep-going`. Every new test fails on the absent vocabulary or API it exercises:
  - grammar and ritual: `BindingKind::Cache`, `CacheName`/`CacheNameError`, `Binding::cache`, `binding::NAME`, `InvalidCacheName`/`DuplicateCacheName`, `OverlappingCacheScope`;
  - engine views and records: `ViewSpec::with_caches`, `CacheBinding`, `AssemblyErrorKind::CacheAsScope`, `EnvelopeCache`/`with_caches`;
  - engine cache store: the `cache_mount` store items (`CacheStore`, `CacheOutcome`, `CachePoint`, `CACHE_HOOK`, `ClearOutcome`, `CacheEntry`), `Attempt::cache_reports`;
  - sandbox: `CacheMount`, `mounting_caches`, `CacheFallback`, `encode_report_noting`/`decode_cache_fallbacks`, `SandboxHandle::wait_reporting`;
  - CLI: `Command::Cache`/`CacheCommand`, the cache `ExecErrorKind`s, `AwakenVisit::caches`.

  The materialization-cache location test asserts `.giwri/materialized` against the current `.giwri/cache`.
  - **Added beyond the plan's list:** a slot path inside a cache path is refused, because cache contents never enter the result graph.

### 2. Implement (green)

- [x] Move the materialization cache to `.giwri/materialized/`, and update the docs that name the path.
- [x] Add the grammar binding kind, its nesting refusal, and its normalization.
- [x] Add the binding to the execution envelope and the reuse key.
- [x] Add the cache store, using the existing UUIDv7, atomic-rename, and descriptor-relative traversal primitives:
  - resolve with claims;
  - build a generation by hardlink copy;
  - replay `upper/`;
  - sync and swap;
  - move to trash and delete when unlocked.
- [x] Add overlay setup in the sandbox helper, including the option checks, Landlock grant, and fallback. Wire publish and discard into Waking terminal paths.
- [x] Add the `giwri cache list|prune|clear` commands.

### 3. Document and dogfood

- [x] Add `cache` to `docs/authored-surface-schema.md` and to the binding section of `docs/storage-and-execution-view-semantics.md`. Update `docs/waking-host-filesystem-boundary.md` to name the cache as a declared, engine-owned path, not a raw host bind.
- [x] Update `examples/real-codex/implement.ritual.toml` to bind whichever cache the prerequisite measurement showed is effective. Record the warm-visit time.

### 4. Validate

- [x] Run `scripts/check.sh`, `scripts/portable-check.sh` and `scripts/dylint.sh`. _(2026-12-24, on the branch rebased onto 7cb42abd: all pass.)_
- [x] Run `cargo fmt --check` and pedantic Clippy with warnings denied.
- [x] Run the full workspace tests, with sandbox conformance under `GIWRI_REQUIRE_SANDBOX`.
- [x] Meet the `scripts/coverage.sh` gate. _(2026-12-24: zero uncovered lines and functions; regions 99.11%.)_
- [x] Fix every failure and rerun the affected checks until all pass, then run `cargo clean`.
