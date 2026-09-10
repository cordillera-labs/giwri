# Plan review round 4 — `agent-plans/2026-09-09-anchored-walk-to-threshold.md`

**Plan:** `agent-plans/2026-09-09-anchored-walk-to-threshold.md` ("the descriptor-anchored walk moves to the crate that owns the boundary")
**Snapshot:** plan read at `2f79b88` on `plans/anchored-walk-to-threshold`, worktree `/home/sonic/Projects/Alex/giwri-fsplan`; the tree it must be true of is `c690984` (`main`), read in `/home/sonic/Projects/Alex/giwri-limits`
**Round:** 4 (rounds 1–3 immutable beside this file; spike: `agent-plans/2026-09-09-publish-partial-without-tamper-spike.md`). Independent adversarial round, scoped to the round-3 fold (`a5c4178`) and the D9–D11 ratification (`2f79b88`).
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2
**Verdict:** `findings` — 5 new findings (0 blocking, 2 major, 3 minor), 0 questions. Round 3's six dispositions: six resolved, none partly, none reopened.

The round-3 fold did what it said. The three `beneath` functions are inherent methods on a departing type, read five things the move makes private to another crate, and one of them calls a `#[cfg(test)]` seam — every one of those premises holds on `c690984`, and moving them is the only shape the tree admits. The nine tests that exercise them need nothing but `std`, `tempfile`, the platform crate and the module's own items. After the fold every seam is consumed in-module. `EnginePrivateLocation::open`/`create` compose over the renamed methods with no private access. P1 is genuinely closed, and P2–P6 are true of the body.

What the fold left is exactly what the fold rule predicts: the new rename class was written against a count that is wrong by two, a site list that is short by one, and it introduces engine vocabulary into the boundary crate through two doors the plan does not name — seven test names and two error-message strings. None of that is blocking. Two of the five are decisions the executor cannot make alone, and both are one sentence each to settle.

---

## Round 3 finding transitions

| Finding | Claimed | Verdict | Evidence |
|---|---|---|---|
| P1 three functions cannot stay: inherent methods on a departing type, private-field readers, one calls a `#[cfg(test)]` seam | fixed — they move as `open_beneath`/`create_beneath`/`beneath`; `EnginePrivateLocation::open`/`create` compose; rename class restored | **resolved** | `anchored_walk.rs:1267` opens `impl AnchoredDirectory`; the three are declared at `:1336`, `:1353`, `:1357` inside it. `engine_private_beneath` reads `anchored.last()` (`:1453`, private), `.fd()` (`:596`, private), `fresh.held` (`:1416`; `held` is the private field at `:491-493`), `FRESH_DIRECTORY_MODE` (`:308`, private const), `beneath_without_symlinks` (`:1725`, private fn), calls `tamper_between_resolutions()` at `:1380` (declared `#[cfg(test)]` at `:432`), and `ordinary_names` (`:1687`, private free fn). Nothing it names is GIWRI: no `giwri_` path, no `ReservedNamePolicy`, no `EnginePrivateLocation` (`grep -c "EnginePrivateLocation::"` → 0 in the module). D6 (plan `:133-159`), item 2.1, item 2.7, item 2.8 and the new rename item all say the functions move; Scope names the three renames; the "claim under test" and Risks say four classes. Correct against the tree — subject to Q1–Q4 below on the fold's own details |
| P2 D3/D8/items 3.3–3.4 describe the superseded fold | fixed | **resolved** | D3 now says `lib.rs:332` "re-exports three names — `EnginePrivateLocation`, `NodeState` and `ReservedNamePolicy`; D8 decides"; `lib.rs:332` is `pub use anchored_walk::{EnginePrivateLocation, NodeState, ReservedNamePolicy};`. D8 ends "`giwri-cli` is untouched" and no longer has the CLI naming a relocated type. Item 3.4: "Nothing is renamed in this item; the only renames are D6's three functions." Scope: "leaves the two policy types behind" |
| P3 class count differs between Scope, claim under test and Risks | fixed — four everywhere | **resolved** | `grep -n "classes"` above the strip line: plan `:5` (Scope) "Four classes … three intra-doc links … exactly three functions are renamed"; `:14` "one of those four classes"; `:276` "one of the four edit classes"; `:309` (Risks) "one of the four classes named in Scope — the `posix`-to-`nix` respelling, the visibility widenings, three intra-doc links, and D6's three function renames". No "three classes" survives above `:320` |
| P4 mode constants left as an open question whose answer is forced | fixed | **resolved** | D7 now: "`FRESH_DIRECTORY_MODE` at `:790` (`settle_fresh_directory`) and `:1416` (`beneath`), `OWNER_EXECUTE` at `:929` (`read_file`) … They move". Tree: `FRESH_DIRECTORY_MODE` read at `:790` and `:1416` only (plus its own doc at `:718`); `OWNER_EXECUTE` read at `:929` only. Both readers are `impl Directory` / `impl AnchoredDirectory` bodies that move |
| P5 item 1.5 contradicts D10 | fixed | **resolved** | Item 1.5: "an integration test under `crates/giwri-sandbox/tests/` that opens a `giwri_threshold::anchored_walk::Directory` on a temporary directory (D10)". D10 says the same, with the `--lib` note; `scripts/coverage.sh:50` is `--lib`; `crates/giwri-sandbox/tests/` and `crates/giwri-threshold/tests/auto_reaped_children.rs` both exist |
| P6 a third broken link at `:1275` | fixed — item 3.5 counts three | **resolved** | Item 3.5 names the two `crate::` links at `:58` and `[`Self::open_engine_private`]` at `:1275`. Tree: `:58` carries `[`crate::publish`]` and `[`crate::capture_walk`]`; `:1275` links `Self::open_engine_private`, and `grep "fn open_engine_private("` finds no such method. But see Q4: the *prose* references to old names are not exhausted by the link list |

---

## New findings

### Q1 — Seven of the nine tests that move are named `*engine_private*`, and the plan requires the test inventory to survive "by name" while ordering the functions and their documentation to drop that vocabulary — **major**

Measured (`sed -n 2790,3034p anchored_walk.rs | grep -c '#\[test\]'` → 9; `grep -c 'fn [a-z_]*engine_private[a-z_]*()'` → 7):

```text
:2800 an_engine_private_anchor_refuses_a_symlinked_final_component
:2832 an_engine_private_anchor_refuses_a_symlinked_intermediate_component
:2858 an_engine_private_anchor_descends_the_whole_remainder
:2877 an_engine_private_anchor_creates_the_remainder_it_is_asked_for
:2893 an_engine_private_creation_refuses_a_link_at_a_component
:2919 an_engine_private_anchor_refuses_a_remainder_that_is_not_ordinary_names
:2939 the_engine_private_anchor_agrees_with_the_whole_path_resolver
```

D6 moves the functions "under names that carry no engine vocabulary". The rename item says "Rewrite the doc comments so they stop saying 'engine-private'". Neither says a word about the seven test functions that will sit beside `open_beneath` in `giwri-threshold` carrying the word the rename exists to remove. Meanwhile item 1.1 records the inventory "as the list that must survive the move intact" and item 5.7 confirms it "survives, by name and count, across the two crates".

An executor has to choose. Keep the names, and the boundary crate's test list says `engine_private` seven times in a module whose D7 argument is that it knows nothing about the engine — while item 5.7 passes. Rename them, and item 5.7 as written fails, because seven names in the step-1 inventory no longer exist. The plan should say which. The honest shape is the second: the seven are renamed with the functions they exercise, the step-1 inventory carries an old-name → new-name map for exactly those seven, and item 5.7 checks by count and by mapped name. That is a fifth kind of hunk, but it is a rename like the other three and is confined to `#[test]` functions.

*Recommendation: fix.* One sentence in the rename item and one clause in item 5.7.

### Q2 — Two production error-message strings say "engine-private"; the rename item scopes its rewrite to doc comments, and the four-class rule classifies a string hunk as a defect — **major**

Measured (`grep -n "engine-private" anchored_walk.rs | grep -v "///\|//"`):

```text
:1423  "the engine-private path resolved to one directory component by component and \
        to another as a whole, so neither resolution is trusted"
:1696  "an engine-private path is a sequence of ordinary names"
```

Both are inside code that moves (`engine_private_beneath` and `ordinary_names`, `:1687`). Neither is a doc comment, so the rename item's "rewrite the doc comments" does not reach them. Neither is a rename, a respelling, a widening or a link, so under Risks — "A hunk that is none of those four is a defect" — an executor who rewrites them has produced a defect by the plan's own review rule, and an executor who leaves them has shipped a boundary-crate mechanism whose refusals say "engine-private" to a caller that may be the sandbox helper.

The change is behaviorally safe if the plan chooses to make it: the only assertions on these strings are `:2928` (`contains("ordinary names")`) and `:3027` (`contains("neither resolution is trusted")`), and both substrings sit outside the words that would change. But safe is not the same as classified. The plan must either name the two strings as accepted residue — in which case D6's "under names that carry no engine vocabulary" is true of the identifiers and false of the messages, and it should say so — or admit them as the one place the four-class rule is extended, with the two line numbers and the two surviving assertion substrings recorded so the reviewer of the diff can check the hunk against the plan rather than against their own judgment.

*Recommendation: fix,* by extending the rename class to "three functions and the two message strings at `:1423` and `:1696`" and noting that `:2928` and `:3027` assert substrings the rewrite does not touch. Leaving engine vocabulary in the mechanism's own refusals is the outcome D6 argued against.

### Q3 — "Eleven tests" is nine — **minor**

`sed -n 2790,3034p anchored_walk.rs | grep -c '#\[test\]'` → 9. The old-name call sites in the test module (`:2808, :2819, :2840, :2863, :2880, :2885, :2900, :2922, :2932, :2951, :2989, :3023`) fall in exactly those nine functions; no test before `:2800` names any of the three functions. The nearest earlier test, `a_directory_swapped_in_before_the_descent_is_refused_with_its_contents_intact` (`:2718`), does not call them. "Eleven" appears in D6, item 2.1, item 2.7 (by implication), the rename item, the round-3 disposition table for P1 — and in round 3 itself, which is where the number entered. The one helper in the range, `refused_the_link` (`:2791`), is not a test and is used only by three of the nine.

The consequence is small: item 1.1's inventory is a count of the whole module, and item 2.6 moves tests by the types they belong to, so nothing is lost. But the plan's own standard is "counted, not recalled", and this number was recalled.

*Recommendation: fix* — nine, in the four places above.

### Q4 — The rename item's doc-reference list is short by one, and a prose module path in the moved body becomes false without being a link — **minor**

The rename item says every site is "three declarations, the two `EnginePrivateLocation` callers, the doc references at :1275, :1351, :1573, :1663, :1672, and the eleven tests". `grep -n "engine_private_beneath\|open_engine_private" anchored_walk.rs` returns one more site outside that list:

```text
:2712    /// is what makes the guard mean what `open_engine_private` says it means —
```

This is inside the doc comment of a test that is *not* one of the nine (`:2718`), and like `:1275` it names a method that does not exist. A rename by search-and-replace catches it; a rename by the plan's list does not.

Separately, `:1192` reads "the only caller is `crate::runtime_cache_reclamation`", in backticks without brackets. It is not an intra-doc link, so `cargo doc` would not flag it and item 3.5's count of three links is exact — but after the move `crate::` is `giwri_threshold`, and the sentence is false. Nothing in the plan's four classes covers a prose path that stops being true. It is the same kind of residue as the `#[cfg(test)]` doc paths round 1 caught at `:58`, one grep further out (`grep -n "crate::" anchored_walk.rs` → `:58`, `:1192`, `:1777`).

*Recommendation: fix* — add `:2712` to the rename item's list and `:1192` to item 3.5 as a prose path to respell to `giwri_engine::runtime_cache_reclamation` (or to drop the path and name the caller in words).

### Q5 — D10's heading cites item 1.3; the witness is item 1.5, which D10's own last sentence says — **minor**

Phase 1 has six `- [ ]` bullets, in order: inventory, rules-check, Publish replacement, `Incomplete` gap, sandbox witness, coverage. D9 → item 1.6 (coverage) is right; `2f79b88` corrected it from 1.4. D11 → item 1.2 (rules-check) is right. D10's heading reads "**D10 (item 1.3): is the sandbox's reachability witness …**" — item 1.3 is the Publish replacement. D10's body ends "Item 1.5 is written to it", which is correct. The ratification commit renumbered D9 and left D10 stale.

*Recommendation: fix* — "(item 1.5)".

---

## What was verified and held

Every count and line the brief asked to be re-measured, on `c690984`:

- **(a)** The three functions use nothing that would need to stay in the engine: their closure is `ordinary_names` (`:1687`), `Self::open` (`:1276`), `beneath_without_symlinks` (`:1725`), `tamper_between_resolutions` (`:432`), `descend` (`:1428`), `last` (`:1453`), `Directory::fd` (`:596`), `Directory.held`, `identity()`, `FRESH_DIRECTORY_MODE` (`:308`), `mkdirat`/`fchmod`/`Mode`/`posix::errno::Errno`, and `std::fs::create_dir_all`. All move or respell; none is GIWRI.
- **(b)** The nine tests at `:2800-3025` import, via the test module's `use` at `:1777-1791`, only `AnchoredDirectory`, `Directory`, `beneath_without_symlinks`, `WITHOUT_OPENAT2`, `BETWEEN_RESOLUTIONS`, `posix::errno::Errno`, `std::{ffi, fs, io, path}` and `tempfile::TempDir`. No `giwri_` path, no `EnginePrivateLocation`. The one `use` line that will need splitting is `:1779`, which also names `ReservedNamePolicy` for the two policy tests at `:2360` and `:2398`.
- **(c)** After the fold, `BETWEEN_RESOLUTIONS` is consumed at `:426, :433, :3021, :3025` and `WITHOUT_OPENAT2` at `:419, :1736, :2970, :2980, :2998` — all in-module. Outside the module the only seam consumer in `crates/` is `publish.rs:7957/7980` (`AFTER_MKDIR`), which D5 deletes; `publish.rs`'s `tamper_displaced_before` (`:5502`) is its own field, not an `anchored_walk` seam.
- **(d)** The five listed doc sites (`:1275, :1351, :1573, :1663, :1672`) are exact. The list is incomplete by one (`:2712`, Q4). No old name is spelled anywhere in `crates/`, `docs/`, `scripts/` or a manifest outside the module; the only other hits are two immutable dated plans under `agent-plans/`.
- **(e)** `EnginePrivateLocation::open` (`:1664`) and `::create` (`:1673`) are one-line calls on `&self.root, &self.relative` — the type's own fields — and touch nothing else. After widening `AnchoredDirectory` (`pub(crate)` at `:528`) and the two wrappers, the composition needs no other access.
- **Counts:** `EnginePrivateLocation::` → 47 across `crates/` (0 in the module; nine engine files and `giwri-cli/src/reclaim_command.rs`); `posix::` → 28; `grep -rl anchored_walk::` → 17 files including the module's own test `use`, so sixteen consumers; `pub(crate)` item declarations → 26; `pub` item declarations → 44; three links (`:58` ×2, `:1275`); three renames; zero outside callers.
- **D6's private-access claims:** `Directory.held` (`:491-493`), `Directory::fd` (`:596`), `AnchoredDirectory::last` (`:1453`), `FRESH_DIRECTORY_MODE` (`:308`), `beneath_without_symlinks` (`:1725`), the seam call at `:1380`, the `WITHOUT_OPENAT2` injection at `:1735-1736`, the two seam flips at `:2980` and `:3021` — every line exact.
- **D7's forced answer:** readers of `FRESH_DIRECTORY_MODE` are `:790` and `:1416`, of `OWNER_EXECUTE` `:929`; no other reader.
- **D8:** `giwri-cli` names `EnginePrivateLocation` at `reclaim_command.rs:30,172` and one doc link at `content_substrate.rs:76`; `lib.rs:326-332` is the comment and the three-name re-export the plan quotes.
- **D9–D11 premises:** `scripts/coverage.sh:47-52` runs `cargo llvm-cov --workspace --all-features --lib` with the default per-file summary and a workspace total, so the per-file rows D9 tells the executor to sum exist; `scripts/rules-check.test.sh` exists for item 1.2's fixture; `crates/giwri-threshold/Cargo.toml` declares `tempfile` under `[dev-dependencies]` and gates `nix` on Linux; `crates/giwri-threshold/src/lib.rs:34-35` gates `process` as D2 assumes.
- **Item 2.2:** the `ReservedNamePolicy` tests are exactly two (`:2360`, `:2398`).
- **Consistency of the fold:** Scope, "The claim under test", D6, D7, D8, items 2.1/2.7/2.8, the rename item, items 3.4/3.5 and Risks agree on four classes, three renames, three links, two policy types, and where the mode constants go. No stale reference to the reversal fold survives above the strip line.

## Questions

None.

## Convergence assessment

| signal | reading |
|---|---|
| Blocking per round | 4 → 2 → 1 → **0**. Monotone; the first zero. |
| New findings per round | 14 → 13 → 6 → **5**. Falling. |
| Second-order share | **5 of 5.** Every finding here cites text the round-3 fold or the ratification commit introduced: the rename class (Q1, Q2), "eleven" (Q3), the site list (Q4), the D9 renumbering that skipped D10 (Q5). |
| Checklist item count | 31 → 32 (one rename item added by round 3). Stable. |
| Premise failures | 0. Every round-3 premise re-measured held. |
| Findings per decision | D6 has now accrued N1, N4, N5, N6, N11 (round 2), P1 (round 3) and Q1–Q4 (this round) — ten findings across three rounds against one decision. |
| Unmeasured premises | 0. |

Ten findings against D6 is well past the §2 "three or more" signal, so the question the process requires is whether the decision itself is the defect. Read the trajectory rather than the count: D6 has *shrunk* each time it was touched — an 85-site rename across 13 files (round 2's N1), then no rename with three functions kept (round 3's P1 showed that impossible against the tree), then three in-module renames. The current D6 is not a design anyone chose; it is the shape the tree forces once `AnchoredDirectory` moves — inherent methods cannot stay, private fields cannot be reached, and the seam cannot cross. This round's four D6 findings are all bookkeeping of that forced shape (a count, a site, seven test names, two strings), none enlarges it, and the tree contradicts nothing in it. I am therefore not raising "delete D6"; the accretion is a decision settling, not a decision growing.

Second-order share of 5/5 for the third consecutive round says the folds are still where defects enter, but the severity floor has dropped to zero blocking and the two majors are each one sentence to settle (Q1: say the seven tests are renamed and 5.7 checks by mapped name; Q2: say the two strings are in or out of the rename class). **Recommendation: fold Q1–Q5, then freeze and execute.** A fifth review round would be reviewing five sentences; the executor running item 1.1 and item 5.7 against the tree is the cheaper reviewer of what remains, and the plan's own red-first structure (items 1.2, 1.5) and the four-class diff rule are what catch anything a reviewer of prose could not.
