# Plan review round 3 — `agent-plans/2026-09-09-anchored-walk-to-threshold.md`

**Plan:** `agent-plans/2026-09-09-anchored-walk-to-threshold.md` ("the descriptor-anchored walk moves to the crate that owns the boundary")
**Snapshot:** plan read at `30efdff` on `plans/anchored-walk-to-threshold`, worktree `/home/sonic/Projects/Alex/giwri-fsplan`; the tree it must be true of is `c690984` (`main`), read in `/home/sonic/Projects/Alex/giwri-limits`
**Round:** 3 (rounds 1 and 2 immutable beside this file; spike: `agent-plans/2026-09-09-publish-partial-without-tamper-spike.md`). Reviewed directly by the session that wrote the fold, at the owner's request, rather than by an independent agent.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2
**Verdict:** `findings` — 6 new findings (1 blocking, 3 major, 2 minor), 0 questions. Round 2's thirteen dispositions: eleven resolved, two partly (N1/N4 — see P1 below, the reversal was applied to the type but not to the functions that share its name).

Round 2 predicted that the D6 reversal "deletes rather than adds". It deleted the rename, and in doing so it re-created round 1's F1 one level down: the functions D6 now keeps in the engine are the ones that call a `#[cfg(test)]` seam and read the private fields of a type that is leaving. The plan's thesis is untouched. Its D6 paragraph, as written, cannot be executed.

---

## New findings

### P1 — D6 keeps three functions that cannot stay: they are inherent methods on a departing type, they read its private fields, and one of them calls a `#[cfg(test)]` seam — **blocking**

D6 says `open_engine_private_beneath`, `create_engine_private_beneath` and `engine_private_beneath` "become engine-side compositions over the moved primitive". Measured against `anchored_walk.rs`:

- All three are inherent methods of `AnchoredDirectory` (`:1336`, `:1353`, `:1357`). Rust does not admit an inherent `impl` on another crate's type, so "engine-side composition" means free functions or an extension trait, and every reference inside the module (`:1573`, `:1663-1674`, and the eleven tests at `:2808-3023`) is rewritten. No checklist item says so.
- `engine_private_beneath` reads what the move makes private to another crate: `anchored.last()` (`:1453`, private), `Directory::fd()` (`:596`, private), the field `fresh.held` (`:1416`, private), `FRESH_DIRECTORY_MODE` (`:308`, private const), `beneath_without_symlinks` (`:1725`, private fn), and `Self::open` (`pub(crate)`). Keeping the function in the engine means `giwri-threshold` must export a way to `mkdirat` and `fchmod` through the deepest held descriptor, its mode policy, and its whole-path witness — five new boundary-crate API items whose only consumer is one engine function.
- `engine_private_beneath` calls `tamper_between_resolutions()` at `:1380`, which is `#[cfg(test)]` (`:432`). That is exactly F1's shape: a `#[cfg(test)]` seam consumed from a different crate. Item 2.7's sentence "All three are used only from inside the module once `publish.rs` stops reaching for one" was true under the fold that moved `EnginePrivateLocation` and is false under the fold that reversed it.
- The eleven tests at `:2800-3025` that exercise these functions set `WITHOUT_OPENAT2` (`:2980`) and `BETWEEN_RESOLUTIONS` (`:3021`). If the functions stay in the engine, those tests stay with them and flip thread-locals in another crate — the same defect twice.

The resolution is the plan's own D7 test, applied to the *functions* rather than to the type. `engine_private_beneath` knows nothing about GIWRI: it takes a root and a relative path, opens the root the ordinary way, descends the remainder no-follow, creates with `mkdirat` through the held parent, and cross-checks against `openat2`. That is kernel knowledge under an engine name. `EnginePrivateLocation` (`:1578`) is the policy — it knows the remainder is `.giwri/runtime` and which half is a claim — and it calls the mechanism from `open`/`create` at `:1664-1674`. It is used by **no** test inside the module (`grep -c "EnginePrivateLocation::" anchored_walk.rs` → `0`; its 47 uses are all in other engine modules and `giwri-cli`).

So: the three functions move with `AnchoredDirectory`, under names that carry no engine vocabulary (for instance `open_beneath` / `create_beneath`, with `beneath` private); `EnginePrivateLocation::open`/`create` become the two-line engine composition D6 was reaching for; the eleven tests move with the mechanism, which keeps every seam in-crate. That restores a rename class of exactly two public names plus one private one, all of whose sites are inside the moved body — so Scope's "Nothing in the moved body is renamed" must be amended to name them, and the "three classes" count becomes four again, honestly this time.

### P2 — D3, D8 and items 3.3 / 3.4 still describe the fold that moved `EnginePrivateLocation` — **major**

Residue the reversal did not reach:

- D3 says `lib.rs:332` "re-exports `NodeState` and `EnginePrivateLocation`" and that "those keep their spelling". The line re-exports three names (`EnginePrivateLocation, NodeState, ReservedNamePolicy`), and D8 deletes two of them. D3 and D8 contradict each other.
- D8 ends "`giwri-cli` declares `giwri-threshold` and names the relocated type directly". Under D6 there is no relocated type. Item 3.3 says the opposite — "Leave `giwri-cli` untouched" — and item 3.3 is the one that is right.
- Item 3.4: "Widen the `pub(crate)` items the engine still consumes, per D7, renaming any that carry engine vocabulary rather than leaving them behind" contradicts Scope ("Nothing in the moved body is renamed, because everything that carries GIWRI vocabulary stays behind"). After P1 the true statement is: two functions are renamed, everything else with GIWRI vocabulary stays.
- Scope: "leaves the one policy type behind". D6 leaves two (`ReservedNamePolicy`, `EnginePrivateLocation`).

### P3 — "The claim under test" says four edit classes; Scope and Risks say three — **major**

Line 14: "every hunk in the moved body falls into one of those four classes". Scope enumerates three; Risks enumerates three. Round 2's N3 was to make this one list; it is one list in two places and a different count in the third. After P1 the count is four (respelling, widening, two doc links, two renames), so the fix is to correct Scope and Risks rather than line 14 — but it must be one number.

### P4 — D7 asks a question of `FRESH_DIRECTORY_MODE` and `OWNER_EXECUTE` whose answer the plan's own rules already force — **major**

D7 says the two mode constants "must be asked explicitly rather than settled by their being private". Measured: `FRESH_DIRECTORY_MODE` is read by `Directory::settle_fresh_directory` at `:790` and by `engine_private_beneath` at `:1416`; `OWNER_EXECUTE` by `Directory::read_file` at `:929`. All three readers are mechanism that moves. A constant read only by moving code cannot stay behind without the mechanism taking the mode as a parameter — a signature change, which Scope forbids. The plan should record that the answer is forced (they move, and the citation of `docs/portable-tree-and-effect-semantics.md` at `:303-308` moves with them as the record of where the number came from), not leave an "explicit question" open that the executor has no freedom to answer differently.

### P5 — Item 1.5 prescribes the shape D10 recommends against — **minor**

Item 1.5: "a `#[cfg(test)]` use of `giwri_threshold::anchored_walk::Directory` inside `giwri-sandbox`". D10's recommendation: an integration test under `crates/giwri-sandbox/tests/`. Whichever the owner ratifies, the checklist item and the decision should say the same thing. Note for D10 that `scripts/coverage.sh` runs with `--lib`, so an integration test is invisible to the coverage gate — which is fine for a reachability witness and is one more reason to prefer it.

### P6 — A third intra-doc link is already broken, and the rename in P1 is the moment to fix it — **minor**

`:1275` links `[`Self::open_engine_private`]`, a method that does not exist (`open_engine_private_beneath` does). It is broken today; nothing enforces it because `scripts/check.sh` does not run `cargo doc`. Item 3.5 counts two links at `:58`, which is exact. When P1 renames the function, this link is rewritten anyway; the item should say three so the executor does not skip one that "was already like that".

---

## What was verified and held

- Every line the plan cites in the evidence table and in item 2.1 exists at that line on `c690984`.
- `grep -c "posix::"` → 28; sixteen consumer modules; `giwri-sandbox` declares `giwri-threshold` unconditionally with the stated reason at `Cargo.toml:17-25`; `giwri-threshold/src/lib.rs` gates `process` at `:34-35` exactly as D2 assumes; `crates/giwri-engine/Cargo.toml:34-39` is the Linux-gated table.
- The only cross-module seam consumer is `publish.rs:7957/7980` (`AFTER_MKDIR`), as the spike said.
- `Directory.held` is a private `OwnedFd` (`:491-493`), which is what makes P1 bite.
- D8's claim: `open_engine_private_beneath`/`create_engine_private_beneath` are named nowhere outside the module (0 sites), so the P1 rename has no consumer cost.

## Convergence assessment

Blocking 2 → 1, findings 13 → 6, second-order share 6 of 6: every finding here was created by the round-2 fold (five by the D6 reversal, one by the class-count edit). That is above the process threshold for the second consecutive round, and it is the pattern the fold rule predicts — a reversal is a fold too. Recommend one more narrow round after P1 is folded, because P1 changes what moves; nothing else here needs a reviewer.
