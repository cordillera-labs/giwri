# Plan: descriptor-anchored filesystem walk and Capture-grant refinement primitive

**Date:** 2026-09-03
**Status:** Complete
**Scope:** One canonical descriptor-relative filesystem walk primitive in `giwri-exec`, anchored at a directory descriptor and never re-resolving a path it has already inspected, serving both the Publish pre-flight/creation walk and the Capture observation walk; Capture-grant refinement for explicit Capture selections built by **composing** the existing `CaptureBoundary` predicate rather than re-deriving it; and a `capture_within` subtree-observation seam so later boundary execution composes the existing Capture implementation instead of duplicating it. Converts `publish_safe`, `publish_safe_file`, and `preserve_root` onto the primitive, closing the check-then-use containment races `DEFERRED.md` names (including the path-based `fs::set_permissions` chmod hazard at `publish.rs:1092`).
**Consumes:** `docs/boundary-summon-semantics.md` §3/§5, `docs/state-transition-and-dataflow-semantics.md` §15, `docs/authored-surface-schema.md` (`[capture]` grammar), DEFERRED entries "Race-resistant descriptor-relative boundary containment" and "Engine-side execution of boundary Activations" (prerequisite half), `crates/giwri-exec/src/publish.rs`, `crates/giwri-exec/src/{capture.rs,capture_walk.rs}`, `crates/giwri-definition/src/{scope.rs,path_overlap.rs,project.rs}`, `crates/giwri-core/src/authority.rs`.
**Unblocks:** boundary-Summon execution (B3/B4 slice) and merge/force Publish (both stack on this primitive).
**Does not implement:** boundary Activation execution in `awaken`; merge/force Publish; any authored-surface or schema change; any change to `PublishAttempt`/`CaptureRecord` canonical bytes; the `private` intent flag; descriptor-based sandbox scope binding (SHI-S2, separately deferred); shared-machine storage mode.

> **Amended 2026-09-03 (post plan-review).** The adversarial plan review corrected four defects in the first draft: the anchor model did not actually preserve current behavior; pattern re-basing had unrepresentable cases and silently changed nested-`.git` semantics; the physical/logical agreement pin was self-contradictory; and the `nix` feature widening was a no-op. This revision incorporates all amendments.

## 1. Settled decisions this plan records

1. **Anchor model (standalone `giwri publish --to`) — preserve current semantics exactly.** The walk starts at `AT_FDCWD` for a relative destination and at `/` for an absolute one, descending **every** component with `openat(O_NOFOLLOW|O_DIRECTORY)`. No lexical rewriting: the destination string, and therefore `DestinationEvidence.root` and every recorded `created` path, stays byte-identical to today. A symlink at **any** component — ancestor or below — remains a recorded `Collision { found: symlink }` refusal, exactly as today's `NodeState::observe` pre-flight produces (verified: `required_directories` observes every ancestor, `publish.rs:936–945`, no-follow via `symlink_metadata`, `:173–176`). "Deepest existing ancestor" is not a separate resolution step: it is simply where the walk transitions from descending held descriptors to creating with `mkdirat` / `openat(O_CREAT|O_EXCL|O_NOFOLLOW)` / `symlinkat` relative to the last held descriptor. The race-closing is that nothing is ever re-resolved: pre-flight hands its descriptor tree to the creation walk, and file modes land via `fchmod` on the creation descriptor (closing the `place_file_bytes` path-based `set_permissions` seam).
2. **Project-anchored mode:** for project-authorized operations the anchor is the project-root descriptor with the same no-follow discipline. Reserved-name policy is **parameterized**: `FirstSegment` (parity with today's `ENGINE_RESERVED_CAPTURE_SEGMENTS` behavior, used by project-anchored Capture) and `EveryDepth` (required by the merge/force slice for operator-anchored walks that may contain a project). The agreement pin asserts that the project-anchored walk refuses **at least** everything `ENGINE_RESERVED_CAPTURE_SEGMENTS` names — a superset of `EnginePrivateRoot::classifies`, which knows only `.giwri`; the pin is written against the wider capture vocabulary and *notes* the classifier's narrower scope rather than asserting equality.
3. **Kernel surface:** the per-component `openat` walk is the **only** production implementation — no `openat2` production path, no fallback matrix. `nix` 0.31.3's `fs`-gated surface carries everything needed (`openat`, `mkdirat`, `fstatat`, `fchmod`, `symlinkat`, `renameat`) and is **already enabled** for `giwri-exec` via workspace feature unioning — no manifest change. A test-only `openat2(RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS)` agreement check is available on this host (`nix::fcntl::openat2` is `cfg(target_os = "linux")`) and must skip cleanly where unavailable. `unsafe_code = "forbid"` stands; safe wrappers only.
4. **One canonical implementation:** the same walk primitive serves Publish pre-flight, Publish creation, and the Capture observation walk. A second path-based walk surviving in any of those callers is a plan failure.
5. **Refinement without re-basing.** An explicit Capture selection (`source`, `include`, `exclude`) is validated as pure algebra (containment proofs over `capture_containment`) but is **never re-based** onto the subtree: patterns stay project-relative, the walk anchors at the `source` subtree while seeding `preserve_directory`'s existing project-relative `prefix` (`capture_walk.rs:265–268`), and the effective predicate is the **conjunction** of the project grant's `CaptureBoundary::participation` and the selection's own participation. This avoids the unrepresentable empty-path pattern (subtree root has no `CapturePattern` spelling), keeps nested reserved names (`sub/.git`) captured exactly as whole-project Capture captures them today, and reuses the one existing grant predicate (`capture_walk.rs:208–229`) instead of duplicating it.
6. **The `Traverse` case is accepted:** a `source` broader than a grant include (grant `include = ["a/b"]`, `source = "a"`) is valid; the composed predicate yields exactly the granted part of the subtree. Widening — a source or include lying **outside** the grant's effective boundary entirely, or re-importing a project-excluded path — is a located, typed error naming the offending pattern.

## 2. Shape of the new code

- **`crates/giwri-exec/src/anchored_walk.rs`** (new): an `Anchor` owning a directory descriptor (`AT_FDCWD`-equivalent, `/`, project root, or subtree), a component-wise descent API returning held descriptors plus `NodeState`-shaped observations, creation methods (`create_dir`, `create_file(bytes, mode)` with `fchmod`-on-descriptor, `create_symlink`), and the parameterized reserved-name policy. Constructible in tests over a temp directory without a project.
- **Refinement validation** (pure, `giwri-definition`): containment proofs only — `validate_refinement(grant: &Capture, source: &CapturePattern, include: &[CapturePattern], exclude: &[CapturePattern]) -> Result<(), RefinementError>` — no pattern synthesis, no filesystem. The composed predicate itself lives with `CaptureBoundary` in `giwri-exec` (`RefinedBoundary` = grant boundary + selection boundary, `participation` = conjunction), because that is where the one canonical predicate already lives.
- **`capture_within` seam (`giwri-exec`):** two entry points with an explicitly stated recording story:
  - `capture_within(project_root, source, refined, authority, …) -> CaptureOutcome` — project-anchored, records a real `CaptureRecord` with the ordinary `SourceRootEvidence` (the project config exists here); used by the boundary-execution slice.
  - `preserve_subtree(anchor, boundary, …) -> ContentDigest` — observation/preservation only, **no** `CaptureRecord`; used by the merge/force slice for destination pre-state preservation, where `SourceRootEvidence`'s project-config shape would be misleading. No `CaptureRecord` byte change in either path.
  Ordinary whole-project `capture()` becomes the trivial caller of the first (anchor = project root, boundary = project grant) and must stay byte-identical.

## 3. Implementation checklist

### Phase 1 — tests first (red)

- [x] Anchored-walk unit tests, by behavior: descent classification parity with `NodeState::observe` (file / dir / symlink / other, symlink never followed at any component); `create_file` mode lands via descriptor; `create_dir` tolerates a concurrently appearing directory (parity with `publish.rs:1048`) but refuses any non-directory occupant; `create_symlink` writes link bytes verbatim; reserved-name policy at `FirstSegment` and `EveryDepth`; error arms (`ELOOP`, `ENOTDIR`, `EEXIST`) each exercised.
- [x] **Race tests the old walk could not stage honestly** (replacing the staged-race admission at `publish.rs:1913–1963`): replacing an already-descended directory with an outside-pointing symlink does not redirect creation (assert where the file physically lands); a symlink swapped in at a to-be-created component fails closed via `O_EXCL|O_NOFOLLOW` and records the same truthful partial a collision records; a symlink swapped in **after file creation, before mode application** cannot redirect the chmod (the `fchmod` pin).
- [x] Behavior-preservation pins for the anchor decision: a symlink ancestor in an absolute `--to` is a recorded collision refusal (pinning today's behavior deliberately); a relative `--to` records verbatim relative evidence paths, unchanged bytes.
- [x] Project-anchored agreement pin per settled decision 2 (superset assertion, table of paths).
- [x] Refinement-validation tests: source inside grant accepted; the `Traverse` composition (decision 6) captures exactly the granted part; source/include fully outside the effective grant refused with the pattern named; an entry re-importing a project-excluded path refused; project excludes always survive composition; `include = []` grant refuses every source; nested `sub/.git` capture parity between whole-project and subtree-anchored walks (decision 5 pin).
- [x] `capture_within` / `preserve_subtree` behavior tests: subtree observation matches the whole-project capture restricted to that subtree, byte-for-byte on shared entries (verbatim symlinks per `capture_walk.rs` tests at `:555` and `:605`); whole-project `capture()` through the new seam produces a byte-identical `CaptureRecord` for a fixture project (behavioral contract preserved before replacement); `preserve_subtree` records no `CaptureRecord`.
- [x] CLI tests extending `crates/giwri-cli/tests/symlink_paths.rs`: publish through a symlinked path component refuses with the collision recorded (today's behavior, now pinned on purpose).

### Phase 2 — refinement validation (giwri-definition, pure)

- [x] Implement `validate_refinement` with located, typed errors; export from `lib.rs`. No filesystem access, no pattern synthesis.

### Phase 3 — anchored walk (giwri-exec)

- [x] Implement `anchored_walk.rs` on the platform crate's `openat` + `{fstatat, mkdirat, fchmod}` + `symlinkat`; export from `lib.rs`. _(Manifest change was required after all: feature unioning does not reach `cargo test -p giwri-exec`, since the sandbox crate depends on this one rather than the other way round, so `fs` and `dir` are named by this crate. The dependency is also bound as `posix` here, because `runtime_realization`'s vocabulary rule holds the generic executor's sources clear of every provider ecosystem's physical model, and the platform crate shares one of those spellings.)_
- [x] Test-only `openat2` agreement check, skipping cleanly where unavailable.

### Phase 4 — convert the callers

- [x] Convert `preflight` / `place_all` / `create_directory` / `create_file` / `create_symlink` / `place_file_bytes` to held descriptors from a single anchored descent; absorb `publish_safe_file`'s separate `fs::metadata(parent)` check-then-use (`publish.rs:810–826`); pre-flight hands descriptors to the creation walk.
- [x] `RefinedBoundary` conjunction over `CaptureBoundary::participation`; `capture_within` and `preserve_subtree` seams; convert `preserve_root` / `preserve_directory` / `observe` to the anchored walk with the seeded project-relative prefix; `capture()` unchanged in signature and recorded bytes.
- [x] Replace the staged-race test admission (`publish.rs:1913–1963` and its comment) with the real race tests; every existing publish/capture behavior test stays green (mechanical setup changes only).

### Phase 5 — documentation and deferral bookkeeping

- [x] Record the anchor model, the symlink-refusal pin, and the reserved-name policy parameterization in `docs/boundary-summon-semantics.md` §5's containment paragraph (short subsection); note the superset relationship to `EnginePrivateRoot` where engine-private paths are documented — reconcile, do not duplicate.
- [x] Update the DEFERRED entry "Race-resistant descriptor-relative boundary containment": primitive and anchor decision done; the entry narrows to its boundary-Activation consumer (next slice).

### Phase 6 — validation

- [x] `bash scripts/dylint.sh` and `bash scripts/check.sh` (fmt, pedantic clippy `-D warnings`, architecture check, duplication ratchet, full workspace tests, `scripts/coverage.sh`) — fix all failures; then `cargo clean` in the worktree before reporting completion.

## 4. Non-goals and guardrails

- No change to `PublishAttempt` / `CaptureRecord` canonical bytes — the pinned-bytes tests (`publish.rs:2242` and capture equivalents) pass unmodified.
- No new `PublicationMode` variant; safe-only remains.
- The grant predicate is `CaptureBoundary::participation`, composed — never re-implemented (one-canonical-implementation law; duplication ratchet).
- The sandbox helper's mount/scope binding is out of scope (SHI-S2 keeps its own DEFERRED entry).
- Coverage law: 100% line/function; every walk error arm has an explicit test.
