# Plan: the descriptor-anchored walk moves to the crate that owns the boundary

**Date:** 2026-09-09
**Status:** Not Started
**Scope:** `crates/giwri-engine/src/anchored_walk.rs` is the repository's descriptor-anchored filesystem mechanism — per-component `openat(O_NOFOLLOW | O_DIRECTORY)`, creation through the descriptor a descent produced, and no re-resolution of an inspected name. It is the mechanism `giwri-threshold` was created to hold, and it lives in a crate the one site with a live defect of exactly its kind cannot reach: `giwri-engine` depends on `giwri-sandbox`, so the sandbox helper's `bind_scope` cannot use it. This plan moves the mechanism to `giwri-threshold`, leaves the one policy type behind in the engine, and changes no behavior anywhere. It is a relocation rather than a redesign — no call is added, removed, or reordered — but it is **not byte-mechanical**, and round 1 was right to attack the claim that it was. Four classes of edit are unavoidable, each enumerable and each required to be visible in review: the platform crate is spelled `posix` in the engine and `nix` in the destination; twenty-six `pub(crate)` items become `pub`; the `#[cfg(test)]` tamper seams cannot cross a crate boundary and need a feature; and two intra-doc links break. Nothing else changes.
**Consumes:** `crates/giwri-engine/src/anchored_walk.rs` and its sixteen consumer modules; `agent-plans/2026-09-08-os-boundary-crate.md`, whose `Does not implement` names this as the next plan; `DEFERRED.md` entries "Race-resistant descriptor-relative boundary containment" (Completed — the entry that produced the module), "Descriptor-based scope binding (TOCTOU)" and "Descriptor-anchored lookup of an expanded materialization-cache entry" (both Pending), and BCAW-M4 inside the `publish.rs` decomposition entry at `DEFERRED.md:503`, which already records a decision about `EnginePrivateLocation`; `docs/boundary-summon-semantics.md` §5.1, which records the anchor model; `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs` `bind_scope`, as the consumer that motivates the move but is not changed by it.
**Unblocks:** the hardening half of `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md`, which becomes *hold, `fstat`, `descriptor_path()`* instead of building a descriptor mechanism inside the sandbox helper; the `DEFERRED.md` materialization-cache anchoring, whose own entry says it waits only for "a slice of its own"; any later filesystem crossing on the sandbox side of the dependency edge; and a possible future boundary lint for path re-resolution, on the model of the process rules.
**Does not implement:** the TOCTOU exploit measurement (T0 remains that plan's, and is not this plan's to pre-empt); the `bind_scope` hardening itself, which needs T0's result first; the materialization-cache lookup change; the capture-allowlist plan's reserved-grammar consolidation; a filesystem dylint rule; any new filesystem semantics, any new authored surface, and any behavioral change whatsoever.

## The claim under test

> Moving the mechanism changes nothing about what it does. Every behavior that held in `giwri-engine` holds identically in `giwri-threshold`, and the only observable difference is which crates can reach it.

The edits the move *does* require are listed in Scope and enumerated in phase 2. They are changes of spelling, visibility, and compilation gating — none of them changes what a call does. A reviewer's job is to confirm that every hunk in the moved body falls into one of those four classes, and to treat any hunk that does not as a defect.

A relocation that quietly alters behavior is the failure this plan is shaped against. `CLAUDE.md` states the governing rule: when refactoring behavior intended to remain semantically unchanged, preserve the existing behavioral contract with tests *before* replacing the old path.

## What is established, and how

Every claim the plan rests on was measured on `c690984` rather than recalled. Anything not listed here is a question for the work, not a premise of it.

| Claim | Evidence |
|---|---|
| The mechanism exists and is descriptor-anchored | `crates/giwri-engine/src/anchored_walk.rs`, 3,034 lines; module doc states the one-resolution rule and the three properties callers depend on |
| The sandbox cannot reach it | `crates/giwri-engine/Cargo.toml` declares `giwri-sandbox`; the edge runs engine → sandbox, so nothing in the sandbox may name an engine module |
| No new crate edge is needed, but the existing one is **Linux-gated** | `crates/giwri-engine/Cargo.toml:34` opens `[target.'cfg(target_os = "linux")'.dependencies]`; `giwri-threshold` is declared inside it at `:39`. Round 1 corrected this: the plan's first version cited the line and missed the table it sits in, which is what drives the re-export question in phase 3 |
| The sandbox already reaches the destination | `crates/giwri-sandbox/Cargo.toml` declares `giwri-threshold` unconditionally, for the portable check's sake |
| One production coupling to GIWRI vocabulary | The only non-test GIWRI import in 3,034 lines is `giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS`, used by `ReservedNamePolicy` and nothing else |
| The policy type does not thread into the mechanism (**verified exhaustively in round 1**) | `ReservedNamePolicy` is a standalone enum with two predicates; no `Directory` method takes one. The module doc at :62 already calls it "the single exception … carried here rather than" belonging here |
| Sixteen consumer modules, all in the engine | `grep anchored_walk::` across `crates/`. **The name list that grep produced was incomplete** — it cannot see a `use` continuation line, and missed `AccessState` (`publish_mutation.rs:60`) and `AnchoredDirectory` (`runtime_cache_reclamation.rs:117`). The move list in phase 2 is therefore derived from the module's own declarations, not from its call sites |
| `mount` can take a held descriptor | `Directory::descriptor_path` exists for "handing to something that takes a pathname and nothing else", and states why `/proc/self/fd/<n>` is not a second resolution |
| `/proc` resolves where `bind_scope` runs | The helper binds scopes at :388, mounts the sandbox's own `/proc` at :406 and pivots at :727; the `/proc/self/uid_map` write at :240 is at the same stage and works, so the host `/proc` is still in the cloned mount table |
| The engine is already Linux-only, undeclared | The **first** cause is not `renameat2`: `mod git_provenance;` (`lib.rs:205`) is ungated and `git_provenance.rs:716` calls `giwri_threshold::process::collect_output` — a Linux-gated dependency — unconditionally, so the engine already cannot resolve off Linux. `nix` 0.31.3 additionally gates `renameat2` on `all(target_os = "linux", target_env = "gnu")`, which `exchange_within` uses under an ungated `mod anchored_walk;` (`lib.rs:198`). Round 1 found the simpler cause; both are pre-existing and neither is created by this move |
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

### Raised by round 1, and needing the owner before execution

**D5 — how the `#[cfg(test)]` tamper seams cross the crate boundary.** This is
the blocking finding, and it is a design question rather than a wording defect.
`AFTER_MKDIR`, `BEFORE_DESCENT` and `BETWEEN_RESOLUTIONS` are `#[cfg(test)]`
thread-locals whose *injection points* are also `#[cfg(test)]` — `settle_fresh_directory`
carries `#[cfg(test)] tamper_after_mkdir(self, name);` at `anchored_walk.rs:780-781`
— and `publish.rs:7957` reaches one from another module to force a race. `cfg(test)`
is true only for the crate being compiled as a test target, so after the move the
seams do not exist when the engine's tests run: the hook is gone and the race
tests silently stop racing. Options:

- **(a) A `testing` feature on `giwri-threshold`**, enabled by `giwri-engine`'s
  `[dev-dependencies]`. Standard, and it makes the seam's existence explicit.
  The cost is that `scripts/check.sh` runs `cargo clippy --workspace --all-targets
  --all-features` and `cargo test --workspace --all-features`, so the seam is
  compiled into ordinary library builds during the gate — never into a release
  build, which does not resolve dev-dependencies, but the gate does see it.
- **(b) Leave the racing tests and their seams in the engine.** Not available:
  the injection points are inside the functions that move.
- **(c) Move the racing tests to `giwri-threshold`.** Available for the seams'
  own tests, not for `publish.rs:7957`, which is a test about Publish.
- **(d) An always-compiled injection point.** Puts a test hook in production code.

*Recommendation: (a), with (c) applied to whichever racing tests are about the
walk rather than about Publish, so the feature carries as little as possible.
The `--all-features` consequence is stated in the module's documentation rather
than discovered by the next reader of a clippy run.*

**D6 — `EnginePrivateLocation` stays in the engine, and the repository already
said so.** `DEFERRED.md:503` (BCAW-M4) records it as "a root-and-remainder path
composition that needs none of the descriptor discipline around it, and is the
separable piece if that file grows again." The plan left the question open
without consulting that entry. It is answered: the type stays, its `open`/`create`
return an `AnchoredDirectory` from the moved module, and that is an ordinary
consumer relationship. *No option needed; the plan was wrong to reopen it.*

**D7 — which `pub(crate)` items become `pub`, and which stay behind.** Twenty-six
must widen for the engine to keep reaching them, which enlarges the boundary
crate's public surface, and two carry engine vocabulary in their names
(`open_engine_private_beneath`). `crates/giwri-engine/src/lib.rs:328` currently
says the held anchor and its creation outcomes are "mechanism no signature
exposes, so it stays inside the crate" — after the move that sentence is false
and must be rewritten either way. *Recommendation: widen what the engine
genuinely consumes, and leave anything whose name is engine vocabulary in the
engine as a thin composition over the moved primitive — `open_engine_private_beneath`
is about `.giwri`, which is policy by the same test that keeps `ReservedNamePolicy`
behind.*

**D8 — the engine's own public re-export must gate or shrink.**
`lib.rs:332`'s `pub use anchored_walk::{EnginePrivateLocation, NodeState,
ReservedNamePolicy};` is ungated, and after the move `NodeState` comes from a
Linux-gated dependency. D3 said these "keep their spelling"; round 1 showed they
cannot, unqualified. *Recommendation: the re-export is gated `#[cfg(target_os = "linux")]`
like every other Linux-only item in that file, which is what the engine's other
gated re-exports at `lib.rs:234-252` already do. This is a consequence of the
pre-existing gating, not a new restriction.*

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
- [ ] Run `scripts/coverage.sh` (no arguments) before any move and record both crates' figures, so the after-figures are compared against measurement rather than memory.

### 2. Split policy from mechanism

- [ ] Create `crates/giwri-threshold/src/anchored_walk.rs` (D1). The move list is derived from the module's declarations rather than from a grep of its call sites, because round 1 showed the latter misses `use` continuation lines: `Directory` (:491), `HeldNode` (:502), `AnchoredDirectory` (:528), `NodeState` (:154), `NodeIdentity` (:208), `AccessState` (:324), `ACCESS_BITS` (:314), `NodeCreation` (:341), `Created` (:379), `Exchanged` (:476), `WITHOUT_OPENAT2`, the free functions, and the module documentation that argues for them. Re-derive the list against the tree at execution time and reconcile any difference before moving anything — it moved once already.
- [ ] Leave `ReservedNamePolicy` and its `giwri_definition` import in `giwri-engine`, in a module of its own, with the **two** tests that exercise it against the authored Capture vocabulary (round 1 counted them; the plan said three).
- [ ] Leave `EnginePrivateLocation` in the engine, per D6 and the decision `DEFERRED.md:503` (BCAW-M4) already recorded. It becomes an ordinary consumer of the moved `AnchoredDirectory`.
- [ ] Gate the new module `#[cfg(target_os = "linux")]` (D2) and state the linux-gnu residual — `renameat2` behind `exchange_within` — in its documentation.
- [ ] Declare the module in `crates/giwri-threshold/src/lib.rs` beside `process`, and extend the crate doc: the crate's subject was always "touching the operating system correctly", and a filesystem name resolved twice is the same class of defect as a process identifier reaped before it is signalled. Say that in one paragraph rather than leaving the second module unexplained.
- [ ] Move the tests that belong to the moved types, and confirm against the invariant above that none of them needs a GIWRI crate. `tempfile` is already in `giwri-threshold`'s dev-dependencies.
- [ ] Carry the three tamper seams across per D5: `AFTER_MKDIR`, `BEFORE_DESCENT` and `BETWEEN_RESOLUTIONS`, their thread-locals, and their injection points at `anchored_walk.rs:780-781` and its siblings. **Red first:** before moving anything, make `publish.rs:7957`'s racing test fail for the right reason by proving the seam is absent under a plain dependency build — a seam that silently stops tampering is a test that silently stops testing, and it is the failure this item exists to prevent.
- [ ] State the `--all-features` consequence of the `testing` feature in the module's documentation: `scripts/check.sh` runs clippy and the suite with `--all-features`, so the seam is compiled in the gate's library builds and never in a release build.

### 3. Repoint the consumers

- [ ] Rewrite the imports in all sixteen consumer modules, adding no re-export shim (D3).
- [ ] Gate `giwri-engine`'s own public re-export at `lib.rs:332` per D8, and rewrite the comment above it at `lib.rs:328` — "mechanism no signature exposes, so it stays inside the crate" stops being true the moment the mechanism is another crate's.
- [ ] Widen the twenty-six `pub(crate)` items the engine still consumes, per D7, leaving anything whose name is engine vocabulary behind as a thin composition.
- [ ] Repair the two `crate::`-relative intra-doc links in the moved body, which resolve to the engine today and will not resolve in their new home.
- [ ] Delete `crates/giwri-engine/src/anchored_walk.rs`'s moved half; the file either becomes the policy module or is removed in favor of one.
- [ ] Respell the platform crate in the moved body: the engine binds it as `posix` under its vocabulary rule, `giwri-threshold` names it `nix`, and round 1 counted twenty-eight sites. This is one of the four edit classes; every hunk it produces is a rename and nothing else. Moving the module out of the engine is what makes the alias unnecessary, which is the vocabulary rule being honored rather than worked around.
- [ ] Confirm the engine's `posix` alias is still needed by what remains, and drop the feature flags that only the moved code required if any become unused.
- [ ] Add `dir` to `giwri-threshold`'s `nix` features. Round 1 measured the two sets: the threshold crate's is *wider* in seven features and missing exactly one, so this is a one-word change rather than the reconciliation the plan implied.

### 4. Say where the mechanism now lives

- [ ] `docs/boundary-summon-semantics.md` §5.1 records the anchor model but names **no** module and no path — round 1 measured `grep -rn anchored_walk docs/` as empty, so there is no path to update. Decide instead whether §5.1 should now name the mechanism's crate, given that the model it describes is about to be reachable from the sandbox as well as the engine. Naming it is the recommendation; a reader of §5.1 currently cannot find the code it describes.
- [ ] `docs/engineering-rules.md` describes the boundary crate's subject; add the filesystem half.
- [x] `DEFERRED.md`: the Completed "Race-resistant descriptor-relative boundary containment" entry names the module by path — correct it, marking it as a relocation rather than reopening a closed item. Update the two Pending entries (TOCTOU, materialization cache) to name the new location as the mechanism they will consume. _(done at authoring, for the same reason)_
- [ ] Add BCAW-M4's `EnginePrivateLocation` sentence to the `DEFERRED.md:503` entry's record once D6 is executed, so the separable piece is recorded as having stayed separable.
- [x] Add the pointer to `agent-plans/2026-09-03-sandbox-scope-toctou-exploit-and-hardening-plan.md` and `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` described under "Sibling plans". _(done at authoring, in the same commit as this plan: a plan that changes a sibling's shape must not leave the sibling silent while it waits for authorization)_

### 5. Validation

- [ ] `cargo fmt --all --check`.
- [ ] `scripts/rules-check.sh`, including the new assertion.
- [ ] `scripts/check.sh` — architecture checks, pedantic Clippy with warnings denied, the full workspace suite, **and the coverage gate**: `check.sh:33` runs `./scripts/coverage.sh`, which takes no arguments. Round 1 caught the plan (and its author's habit) treating coverage as a separate run; doing both pays for two instrumented builds of the whole workspace.
- [ ] `scripts/portable-check.sh` — the gate that proves the new module's platform gating is right, and the one `scripts/check.sh` does not run.
- [ ] `scripts/dylint.sh` over the whole workspace.
- [ ] Compare the coverage figures `check.sh` produced against those recorded in step 1 — no second run. The moved tests move with their code, so both crates should hold; a drop means the split left a test behind or took one it should not have.
- [ ] Confirm the recorded test inventory from step 1 survives, by name and count, across the two crates.
- [ ] Run `cargo clean` in the worktree before reporting completion.

## Risks

**The coverage gate is the sharpest.** `giwri-threshold` currently holds 100% lines and functions over one module; it gains roughly 1,585–1,716 production lines and their tests at once — round 1 measured the range and corrected the plan's "~1,250", which had been taken from the position of the first `#[cfg(test)]` rather than from the module's actual production body. The tests move with the code, so the arithmetic should hold, but "should" is why step 1 records the before-figures and step 5 compares against them.

**A test that needs GIWRI vocabulary is a signal, not an obstacle.** If one is found mid-move, the answer is to leave it and its type in the engine, not to add a dev-dependency. The invariant is the point of the exercise.

**The diff is large and mechanical, which is the dangerous combination.** 3,034 lines moving between crates with sixteen import sites is exactly the shape in which a behavioral change hides unnoticed. The mitigation is that every edit to the moved body falls into one of four named classes, and a reviewer can enumerate them: the `posix`-to-`nix` respelling, the twenty-six visibility widenings, the tamper seams' feature gate, and two intra-doc links. No signature, no order and no condition changes. A hunk that is none of those four is a defect.

Round 1 rejected the stronger claim this plan first made — that the diff would show only a module path, a gate and a removed type — and it was right to. A plan that promises a cleaner diff than it can deliver trains its reviewer to wave through the hunks that do not match.

---

## Review history

_Everything below this line is the record of how the plan got its present shape. It is strippable: nothing above depends on it._

### Round 1 — `agent-plans/2026-09-09-anchored-walk-to-threshold-review-round-1.md`

Independent adversarial round against the plan at `527f327`, tree at `c690984`. Fourteen findings (4 blocking, 4 major, 6 minor) and four questions. Fourteen of the plan's claims were verified and held — including the structural invariant the whole split rests on, which round 1 checked exhaustively rather than taking on trust.

The round's own assessment names the pattern: eleven of the fourteen trace to one claim, that the move is byte-mechanical. It is not, and the plan now says so in its Scope rather than in a risk note nobody reads before writing code.

| Finding | Severity | Disposition |
|---|---|---|
| F1 `AFTER_MKDIR` and its sibling seams are `#[cfg(test)]` and cannot cross a crate boundary; `publish.rs:7957` consumes one cross-module | blocking | **fixed** — D5 states the four options and recommends a `testing` feature with the racing walk tests moved; phase 2 gains three items, one of them red-first. The `--all-features` consequence of `check.sh:30,32` is stated rather than left to be discovered |
| F2 the "names in use" list is incomplete; `grep` cannot see `use` continuation lines | blocking | **fixed** — the move list is now derived from the module's declarations with line numbers, and phase 2 requires re-deriving it against the tree before anything moves |
| F3 the platform crate is `posix` in the engine and `nix` in the destination; 28 sites, no checklist item | blocking | **fixed** — named as one of the four edit classes, with its own item. The alias becoming unnecessary is the engine's vocabulary rule being honored, not worked around |
| F4 item 4.1 is not executable: `grep -rn anchored_walk docs/` is empty | blocking | **fixed** — §5.1 names no module, so there is no path to update. The item becomes a decision about whether §5.1 should now name one, with naming recommended |
| F5 26 `pub(crate)` items must widen; two carry engine vocabulary; `lib.rs:328`'s comment becomes false | major | **fixed** — D7, and an item that rewrites the comment. Engine-vocabulary items stay behind by the same test that keeps `ReservedNamePolicy` |
| F6 `EnginePrivateLocation` left undecided, though `DEFERRED.md:503` (BCAW-M4) already decided it | major | **fixed** — D6 closes it by citing the record. The plan was wrong to reopen a settled question, and BCAW-M4 is added to `Consumes` |
| F7 D3's "keep their spelling" cannot hold: `lib.rs:332` is ungated and `giwri-threshold` is a Linux-gated dependency | major | **fixed** — D8. The evidence table's `Cargo.toml:39` row is corrected: the line was right, the table it sits in was missed |
| F8 `Status: Not Started` while items 4.3/4.4 are already applied on the branch | major | **fixed** — both ticked and marked _(done at authoring)_, with the reason: a plan that changes a sibling's shape must not leave the sibling silent while it waits for authorization |
| F9 "~1,250 production lines" is really ~1,585–1,716 | minor | **fixed** in Risks |
| F10 "three tests" is two | minor | **fixed** in phase 2 |
| F11 `coverage.sh` takes no arguments, and `check.sh:33` already runs it | minor | **fixed** — phase 5 no longer pays for two instrumented builds. This corrected a standing habit of the plan's author, not just the plan |
| F12 the threshold `nix` feature set is wider in seven features and missing only `dir` | minor | **fixed** — a one-word item replaces a reconciliation |
| F13 two `crate::` intra-doc links break on the move | minor | **fixed** — an item in phase 3, and one of the four named edit classes |
| F14 the engine is already unresolvable off-Linux via `git_provenance.rs:716`, a stronger cause than `renameat2` | minor | **fixed** — the evidence table now leads with the simpler cause and keeps `renameat2` as the second |

**Questions carried to the owner:** D5 is the only one that must be answered before execution; D6, D7 and D8 carry recommendations that follow from evidence rather than from taste, and are marked as ratifiable in one pass.
