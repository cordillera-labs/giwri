# Plan: the descriptor-anchored walk moves to the crate that owns the boundary

**Date:** 2026-09-09
**Status:** Not Started
**Scope:** `crates/giwri-engine/src/anchored_walk.rs` is the repository's descriptor-anchored filesystem mechanism — per-component `openat(O_NOFOLLOW | O_DIRECTORY)`, creation through the descriptor a descent produced, and no re-resolution of an inspected name. It is the mechanism `giwri-threshold` was created to hold, and it lives in a crate the one site with a live defect of exactly its kind cannot reach: `giwri-engine` depends on `giwri-sandbox`, so the sandbox helper's `bind_scope` cannot use it. This plan moves the mechanism to `giwri-threshold`, leaves the one policy type behind in the engine, and changes no behavior anywhere. It is a relocation, not a redesign: no call is added, removed, or reordered, and every existing test moves with the code it tests.
**Consumes:** `crates/giwri-engine/src/anchored_walk.rs` and its sixteen consumer modules; `agent-plans/2026-09-08-os-boundary-crate.md`, whose `Does not implement` names this as the next plan; `DEFERRED.md` entries "Race-resistant descriptor-relative boundary containment" (Completed — the entry that produced the module), "Descriptor-based scope binding (TOCTOU)" and "Descriptor-anchored lookup of an expanded materialization-cache entry" (both Pending); `docs/boundary-summon-semantics.md` §5.1, which records the anchor model; `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs` `bind_scope`, as the consumer that motivates the move but is not changed by it.
**Unblocks:** the hardening half of `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`, which becomes *hold, `fstat`, `descriptor_path()`* instead of building a descriptor mechanism inside the sandbox helper; the `DEFERRED.md` materialization-cache anchoring, whose own entry says it waits only for "a slice of its own"; any later filesystem crossing on the sandbox side of the dependency edge; and a possible future boundary lint for path re-resolution, on the model of the process rules.
**Does not implement:** the TOCTOU exploit measurement (T0 remains that plan's, and is not this plan's to pre-empt); the `bind_scope` hardening itself, which needs T0's result first; the materialization-cache lookup change; the capture-allowlist plan's reserved-grammar consolidation; a filesystem dylint rule; any new filesystem semantics, any new authored surface, and any behavioral change whatsoever.

## The claim under test

> Moving the mechanism changes nothing about what it does. Every behavior that held in `giwri-engine` holds identically in `giwri-threshold`, and the only observable difference is which crates can reach it.

A relocation that quietly alters behavior is the failure this plan is shaped against. `CLAUDE.md` states the governing rule: when refactoring behavior intended to remain semantically unchanged, preserve the existing behavioral contract with tests *before* replacing the old path.

## What is established, and how

Every claim the plan rests on was measured on `c690984` rather than recalled. Anything not listed here is a question for the work, not a premise of it.

| Claim | Evidence |
|---|---|
| The mechanism exists and is descriptor-anchored | `crates/giwri-engine/src/anchored_walk.rs`, 3,034 lines; module doc states the one-resolution rule and the three properties callers depend on |
| The sandbox cannot reach it | `crates/giwri-engine/Cargo.toml` declares `giwri-sandbox`; the edge runs engine → sandbox, so nothing in the sandbox may name an engine module |
| No new crate edge is needed | `crates/giwri-engine/Cargo.toml:39` already declares `giwri-threshold`; the engine reaches `giwri_threshold::process` from `git_provenance.rs` and `hermetic_store_tooling.rs` |
| The sandbox already reaches the destination | `crates/giwri-sandbox/Cargo.toml` declares `giwri-threshold` unconditionally, for the portable check's sake |
| One production coupling to GIWRI vocabulary | The only non-test GIWRI import in 3,034 lines is `giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS`, used by `ReservedNamePolicy` and nothing else |
| The policy type does not thread into the mechanism | `ReservedNamePolicy` is a standalone enum with two predicates; no `Directory` method takes one. The module doc at :62 already calls it "the single exception … carried here rather than" belonging here |
| Sixteen consumer modules, all in the engine | `grep anchored_walk::` across `crates/`; the names in use are `AFTER_MKDIR`, `Created`, `Directory`, `EnginePrivateLocation`, `Exchanged`, `NodeCreation`, `NodeIdentity`, `NodeState`, `ReservedNamePolicy` |
| `mount` can take a held descriptor | `Directory::descriptor_path` exists for "handing to something that takes a pathname and nothing else", and states why `/proc/self/fd/<n>` is not a second resolution |
| `/proc` resolves where `bind_scope` runs | The helper binds scopes at :388, mounts the sandbox's own `/proc` at :406 and pivots at :727; the `/proc/self/uid_map` write at :240 is at the same stage and works, so the host `/proc` is still in the cloned mount table |
| The engine is already linux-gnu-only, undeclared | `nix` 0.31.3 gates `renameat2` on `all(target_os = "linux", target_env = "gnu")`; `anchored_walk` imports it unconditionally and `mod anchored_walk;` (`lib.rs:198`) carries no `cfg` |
| The engine is outside the portable check | `scripts/portable-check.sh` runs one command: `cargo check -p giwri-sandbox --target "${TARGET}"` |

The last two together are why the gating question below is a *declaration* of an existing constraint rather than a new restriction.

## Decision record

Ratified by the owner on 2026-09-09 in conversation, on the recommendations
below. The reasoning is kept because a decision whose reason is lost is a
decision that gets relitigated.

**D1 — the module keeps the name `anchored_walk`.** `giwri_threshold::anchored_walk`
is what every consumer already spells, so the sixteen import rewrites are purely
a crate-path change. `filesystem` would have matched `process` as a subject name
at the cost of renaming something whose current name already states its
responsibility.

**D2 — the module is gated `#[cfg(target_os = "linux")]`, as the crate's other
module is, and the residual is stated rather than solved.** The gate is required:
`scripts/portable-check.sh` reaches `giwri-threshold` through `giwri-sandbox`, and
an ungated module referencing `nix` fails that check. The gate is also *broader*
than the module's true constraint, which is linux-gnu — `nix` gates `renameat2`,
which `exchange_within` uses, on `all(target_os = "linux", target_env = "gnu")`.
Gating that one method more narrowly would make a musl build possible for
everything else, and nothing builds musl today; inventing a configuration nobody
has asked for is the worse trade. The module's documentation states the residual
so the next reader of a musl build failure finds the answer beside the cause.

**D3 — all sixteen consumers are repointed; no re-export shim.** A
`pub use giwri_threshold::anchored_walk::…` in the engine would leave the
consumers untouched and leave the engine looking like the mechanism's owner,
which is the confusion the move exists to end. `crates/giwri-engine/src/lib.rs:332`
re-exports `NodeState` and `EnginePrivateLocation` as part of the engine's own
public surface; those keep their spelling, because they are the engine's
vocabulary rather than a redirect to somebody else's module.

**D4 — this move is sequenced before the TOCTOU plan's T2, and independently of
its T0 and T1.** See "Sibling plans" for what that changes and what it does not.

## Sibling plans

**`agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md` (Not Started).** Its T0 is a real-kernel exploitability measurement against the *unmodified* helper; it touches no source and is blocked by nothing here, so it may run before, during, or after this plan. Its hardening half is what this plan changes: with the mechanism reachable, descriptor-anchored binding becomes holding the scope source, taking the dir-vs-file decision through the held descriptor, and passing `descriptor_path()` as the mount source — rather than building a descriptor mechanism inside the helper that would later be relocated. That plan's round-2 review already flagged the sequencing question ("if the TOCTOU hardening lands descriptor-anchored mount attachment inside `bind_scope` first, the filesystem slice inherits a mechanism it must then move"). This plan answers it: the move goes first, and T0 is independent of both. *That plan is updated by this one, not superseded — its measurement discipline is untouched.*

**`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` (Not Started).** It creates `crates/giwri-definition/src/reserved.rs` and moves `ENGINE_RESERVED_CAPTURE_SEGMENTS` there, noting today's fragmentation and that `anchored_walk.rs` is one of the importers. That import is exactly the one production coupling this plan leaves behind in the engine with `ReservedNamePolicy`. The two are compatible in either order, and each makes the other slightly smaller: after this plan, the moved mechanism imports nothing from `giwri-definition` at all, and `ReservedNamePolicy` is the only anchored-walk-descended thing their consolidation has to reach. *No change of substance is needed in that plan; a pointer is added so neither is executed in ignorance of the other.*

**`agent-plans/2026-09-08-os-boundary-crate.md` (Complete).** Its `Does not implement` says "which filesystem invariants follow, and in what order, is the next plan." This is that plan. A completed plan is a dated record of work done and is **not** edited: the forward pointer belongs here, in `Consumes`, rather than in a rewrite of history.

## The structural invariant this plan must not break

> `giwri-threshold` depends on no other GIWRI crate — in `dependencies` or in `dev-dependencies`.

The crate's own documentation states its position: "Beside `giwri-domain`, not beneath it… Neither depends on the other." That is what lets `scripts/portable-check.sh` reach it cheaply and what keeps it from becoming the dumping ground its position invites. The split of `anchored_walk` is therefore not a matter of taste: anything that needs GIWRI vocabulary **stays in the engine**, and that includes the tests. If a moved test needs `giwri_definition` or `giwri_domain`, the split is in the wrong place and the test stays behind with the type it exercises.

## Implementation checklist

### 1. Pin the contract, and make the new invariants fail first

The moved behavior is guarded by tests that already exist and must not change. What does not yet exist is a guard on the *structure*, and those are written red.

- [ ] Record the full inventory of `anchored_walk`'s current tests (names, count) from a clean `cargo test -p giwri-engine` run, as the list that must survive the move intact.
- [ ] Add a `scripts/rules-check.sh` assertion that `crates/giwri-threshold/Cargo.toml` names no `giwri-` crate in any dependency table, with a `rules-check.test.sh` fixture. **Red first:** confirm it fails against a manifest that names one, before the move gives it something to protect.
- [ ] Add a compile-level witness that the sandbox can reach the mechanism — a `#[cfg(test)]` use of `giwri_threshold::anchored_walk::Directory` inside `giwri-sandbox`. **Red first:** it does not compile today, and that failure *is* the defect this plan closes.
- [ ] Run `scripts/coverage.sh --lib` before any move and record both crates' figures, so the after-figures are compared against measurement rather than memory.

### 2. Split policy from mechanism

- [ ] Create `crates/giwri-threshold/src/anchored_walk.rs` (D1) holding `Directory`, `HeldNode`, `NodeState`, `NodeIdentity`, `AccessState`, `Created`, `Exchanged`, `NodeCreation`, `AFTER_MKDIR`, `WITHOUT_OPENAT2` and the module documentation that argues for them.
- [ ] Leave `ReservedNamePolicy` and its `giwri_definition` import in `giwri-engine`, in a module of its own, with the three tests that exercise it against the authored Capture vocabulary.
- [ ] Decide `EnginePrivateLocation`'s home by the same rule — its name is engine vocabulary and its subject is `.giwri`, so it stays unless the split proves it is pure mechanism.
- [ ] Gate the new module `#[cfg(target_os = "linux")]` (D2) and state the linux-gnu residual — `renameat2` behind `exchange_within` — in its documentation.
- [ ] Declare the module in `crates/giwri-threshold/src/lib.rs` beside `process`, and extend the crate doc: the crate's subject was always "touching the operating system correctly", and a filesystem name resolved twice is the same class of defect as a process identifier reaped before it is signalled. Say that in one paragraph rather than leaving the second module unexplained.
- [ ] Move the tests that belong to the moved types, and confirm against the invariant above that none of them needs a GIWRI crate. Add `tempfile` to `giwri-threshold`'s dev-dependencies if the moved tests need it — it is already there.

### 3. Repoint the consumers

- [ ] Rewrite the imports in all sixteen consumer modules, adding no re-export shim (D3), and leave `giwri-engine`'s own public re-exports at `lib.rs:332` spelled as they are.
- [ ] Delete `crates/giwri-engine/src/anchored_walk.rs`'s moved half; the file either becomes the policy module or is removed in favor of one.
- [ ] Confirm the engine's `posix` alias is still needed by what remains, and drop the feature flags that only the moved code required if any become unused.
- [ ] Confirm `giwri-threshold`'s `nix` feature list covers what the moved module uses — the engine enabled `fs`, `dir`, `user`; the threshold crate's set is narrower today.

### 4. Say where the mechanism now lives

- [ ] `docs/boundary-summon-semantics.md` §5.1 records the anchor model and names the module; update the path.
- [ ] `docs/engineering-rules.md` describes the boundary crate's subject; add the filesystem half.
- [ ] `DEFERRED.md`: the Completed "Race-resistant descriptor-relative boundary containment" entry names the module by path — correct it, marking it as a relocation rather than reopening a closed item. Update the two Pending entries (TOCTOU, materialization cache) to name the new location as the mechanism they will consume.
- [ ] Add the pointer to `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md` and `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` described under "Sibling plans".

### 5. Validation

- [ ] `cargo fmt --all --check`.
- [ ] `scripts/rules-check.sh`, including the new assertion.
- [ ] `scripts/check.sh` — architecture checks, pedantic Clippy with warnings denied, the full workspace suite.
- [ ] `scripts/portable-check.sh` — the gate that proves the new module's platform gating is right, and the one `scripts/check.sh` does not run.
- [ ] `scripts/dylint.sh` over the whole workspace.
- [ ] `scripts/coverage.sh --lib`, compared against the figures recorded in step 1. The moved tests move with their code, so both crates should hold; a drop means the split left a test behind or took one it should not have.
- [ ] Confirm the recorded test inventory from step 1 survives, by name and count, across the two crates.
- [ ] Run `cargo clean` in the worktree before reporting completion.

## Risks

**The coverage gate is the sharpest.** `giwri-threshold` currently holds 100% lines and functions over one module; it gains roughly 1,250 production lines and their tests at once. The tests move with the code, so the arithmetic should hold, but "should" is why step 1 records the before-figures and step 5 compares against them.

**A test that needs GIWRI vocabulary is a signal, not an obstacle.** If one is found mid-move, the answer is to leave it and its type in the engine, not to add a dev-dependency. The invariant is the point of the exercise.

**The diff is large and mechanical, which is the dangerous combination.** 3,034 lines moving between crates with sixteen import sites is exactly the shape in which a behavioral change hides unnoticed. The mitigation is that nothing in the moved body is edited: no signature, no order, no condition. A review should be able to diff the moved file against its original and find only the module path, the gate, and the removed policy type.
