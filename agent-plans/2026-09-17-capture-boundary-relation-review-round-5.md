# Plan review round 5 — `agent-plans/2026-09-17-capture-boundary-relation.md`

**Plan:** `agent-plans/2026-09-17-capture-boundary-relation.md` ("one Capture boundary relation, one reserved grammar")
**Snapshot:** `e6c0262` ("docs(plan): fold slice 1 round 4 — two tables, one per crate"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. `e6c0262` is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`. `agent-plans/2026-09-17-crate-responsibilities.md` is read at `origin/plans/crate-responsibilities` (`f592b2c`) as context only; the plan does not depend on it.
**Round:** 5. Prior rounds: round 1 on `eff677d` (12 findings, 2 questions), round 2 on `60b2f88` (12 of 12 resolved, 9 new), round 3 on `19a3754` (21 of 21 resolved, 13 new), round 4 on `532b7e3` (34 of 34 resolved, 8 new). The fold is `e6c0262`.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — 40 of 42 prior findings resolved, **P35 and P40 reopened**; 5 new findings (0 blocking, 2 major, 3 minor).

**There is no blocking finding.** Round 4's blocker (P37) is gone, the two tables are constructible from the surfaces the plan names, and the measurement's arithmetic is right. What this round found is one class of defect repeated: the fold corrected the Design copy of two sentences and left the `Does not implement` copy of each, which is the copy both findings actually quoted. Everything else is single clauses.

---

## Prior findings

### P1–P34 — **all confirmed still resolved**

The fold is 31 changed lines in one plan plus one line in the parent (`git show e6c0262 --stat`), and a word-diff shows it touched only the Scope's sequencing sentence, three Design bullets, five checklist items and the history. I re-checked, on `1866f7e`, every mechanic the round-3-closed findings turn on, and each still holds:

- **P1, P22, P23** — the home and the placements: `crates/giwri-domain/src/authority.rs:95` (`from_canonical_static(".giwri")`), `crates/giwri-definition/src/capture_refinement.rs`, `crates/giwri-definition/src/project.rs:114` (`useless_narrowing`), `crates/giwri-definition/src/grammar/`, `crates/giwri-engine/src/capture_walk.rs` all exist at the paths the phase headings name; the relation and `useless_narrowing` are still one crate apart from nothing.
- **P3, P15, P28** — `covers` (`:141`), `grant_reaches` (`:166`) and `grant_authorizes` (`:193`) are plain private `fn`s and `mod tests` at `:259` is their child, so the agreement test is placeable with no visibility change; the two pre-checks still precede the two predicates.
- **P4, P12, P16** — `swallowing_exclude` is still `project.rs:165` with its `.find`, and the nested `if let NodeDisposition::Excluded { by: ExcludeIndex::Authored(i) }` is in both the Design bullet and the phase-2 item.
- **P5** — the literal-expected-value shape survives the rewrite: "today's `Participation` answer recorded as a literal per row".
- **P7, P17** — `crates/giwri-engine/src/lib.rs:351` still re-exports `Participation`, and `crates/giwri-definition/src/lib.rs:91-93` still re-exports `ENGINE_RESERVED_CAPTURE_SEGMENTS` from `scope`; both edits are named.
- **P9** — the `DEFERRED.md` choreography is intact and in order. `DEFERRED.md:490-497` still carries the first option, the `docs/boundary-summon-semantics.md` prerequisite (`:495`), the **Until then** clause (`:496`) and `Status: Pending` (`:497`).
- **P10** — four `*(guard)*` labels (`:60`, `:61`, `:62` inline, `:70`), all on assertions that pass on `1866f7e`; `exclude_refines_no_include` and `exclude_refines_empty_capture` are still the warnings `useless_narrowing` produces.
- **P18, P31** — the phase-4 grep still carries all four alternatives; I ran it (below).
- **P20, P34** — `crates/giwri-engine/src/reserved_name_policy.rs:11` is `use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;` and the phase-2 item still keeps that path.
- **P24, P25, P26, P32** — the template is still left alone; no `init_command.rs` item, no "two comment lines", no manifest-name analogy, and the grep's by-design exclusion clause survived the rewrite of that item.
- **P27, P33** — the golden table is in `capture_walk.rs`'s test module; `covers` is `pub(crate)` with no hedge.
- **P29** — the lore deletion is unchanged: `crates/giwri-lore/src/lore_store.rs:72` is the only production definition and phase 2 still deletes it with the re-export.

### P35 — the measurement inverted the template's visibility — **reopened**

The Design copy is fixed, and fixed by the finding's option 1. `Design`, "What holds the single spelling" now reads:

> seventeen production hits under a substring match: six genuine spellings (this slice's imports), three prose lines inside the `giwri init` template's raw string (which a substring match sees and a quoted-literal match does not), and eight false positives of three shapes …

That is true, and 6 + 3 + 8 = 17 reconciles with round 4's re-derivation exactly (re-measured below).

The finding's last paragraph, however, named a second instance: "The same inversion is in `Does not implement`: 'the template spells the names inside one raw string a line-oriented rule cannot see.'" That sentence is **unchanged** at the plan's line 8:

> the template spells the names inside one raw string a line-oriented rule cannot see

So the plan now states, four lines apart, that a substring match does see the template's three lines and that a line-oriented rule cannot. Both clauses are read by the same future audience — the rule author — and the false one is the one in the bullet that tells them the rule is deferred.

**Recommendation: fix**, one clause, the same edit as in Design: "…the template spells the names inside one raw string, which a substring rule sees and no existing comment mask removes". Severity stays **major** for the same reason round 4 gave: the clause misdirects the rule this slice defers.

### P36 — the masking precedent does not reach the template — **resolved**

Design now reads: "The manifest-name rule masks Rust comments as prose; TOML `#` lines inside a raw string are prose the same way, though that rule's mask does not see them." That is what `scripts/rules-check.sh`'s `mask()` does (`:284-293`, a lexical Rust-comment mask), and it no longer claims the precedent covers the template's lines.

### P37 — "one shared case list" cannot be read from two crates — **resolved**

The cross-crate read is gone. The two `giwri-engine` items no longer name the definition list: the golden table is "over the grant shapes the Design names, each crossed with no selection and one narrowing selection", and the `conjoin` item reads "any grant × selection pair from the **golden table**". The Design bullet states the separation and the reason ("The engine cannot index the definition list — no crate exposes test fixtures across the boundary and the engine's dev-dependencies are `tempfile` and two Linux fixtures"), which is the finding's option 1. The remaining in-crate visibility question the finding raised in passing is P47 below, raised as new and minor rather than held against a closed blocker.

### P38 — the list's rows are node-level, two items index it by grant × selection — **resolved**

The engine table now has its own row shape, stated in Design as "rows of `(grant Capture, optional selection Capture, node) → Participation`", and the phase-1 item repeats it. The relation's list keeps `(Capture, node) → NodeDisposition`. Neither reads the other, so the dimension mismatch cannot arise. The one cell of the cross that has no instance is P44.

### P39 — the second path to `PROJECT_MANIFEST` — **resolved**

Both halves are gone and the reasoning is recorded. Design: `grammar/reserved.rs` sits "beside `documents.rs`, which keeps `PROJECT_MANIFEST` as its only home (a second path to it would be a re-export with no consumer, the shape this slice deletes from `giwri-lore`)". Phase 2 is now "re-export the three from `giwri_domain`" with no fourth name; the phase-1 assertion "`PROJECT_MANIFEST` is the same item through both paths" is deleted. The only two occurrences of `PROJECT_MANIFEST` left in the plan are that negative Design clause and the history entry. The parent agrees: its slice table row 1 gives this slice "the engine-reserved half of decision 2's reserved grammar (home in `giwri-domain`, re-exported through `grammar/reserved.rs`)" and decision 2 says nothing about the manifest name.

### P40 — `registry.giwri` attributed to `.git` — **reopened**

The finding quoted `Does not implement`. That sentence is verbatim unchanged at line 8:

> the existing literal rule is a substring matcher whose extension to `.git` trips on `self.git` and `registry.giwri`

`registry.giwri` contains no `.git` (`crates/giwri-store/src/durable_registry.rs:120`, `crates/giwri-lore/src/lore_store.rs:1062`, `crates/giwri-store/src/durable_content_index.rs:25`), so the attribution is still wrong in the clause the finding cited. What the fold corrected is the Design measurement's parenthetical, which now reads "(`self.git` for `.git`; `registry.giwri` and the sibling names `.giwri-publish.` and `.giwri-reclamation.lock` for `.giwri`)" — right, and a different sentence. The history entry "P35 and P40 — … with `registry.giwri` on the `.giwri` side" is true of Design only.

**Recommendation: fix**, same single edit as P35 and in the same bullet: "whose extension to the reserved names trips on `self.git` (`.git`) and `registry.giwri` (`.giwri`)". **Minor**, as before.

### P41 — the grep's expected remainder — **resolved**

Phase 4 now reads "only `crates/giwri-domain/src/reserved.rs`, `#[cfg(test)]` regions, and the six lines in `crates/giwri-definition/src/ritual/tests.rs` (a test file with no marker inside it)". I ran the grep read-only on `1866f7e`: 74 lines, and `crates/giwri-definition/src/ritual/tests.rs` contributes exactly six (`:250-253`, `:256`, `:257`), none of which sits under a `#[cfg(test)]` line in that file. The remainder is now checkable without re-deriving the tree's file conventions. The count sentence the same edit added is P45.

### P42 — the crate plan performs the same extraction — **resolved**

The Scope's sequencing sentence now ends: "and its own extraction of `ENGINE_RESERVED_CAPTURE_SEGMENTS` into `crates/giwri-domain/src/reserved.rs` means this slice then adds the two named constants beside an array that is already there rather than creating the file." That matches `origin/plans/crate-responsibilities` (`f592b2c`) precisely on both facts the brief names: its D4 `giwri-domain` row says the array goes "from `scope.rs`, into a new `reserved.rs`, re-exported by grammar so `reserved_name_policy.rs`'s import needs only the crate name changed", and its phase item says "extract `ENGINE_RESERVED_CAPTURE_SEGMENTS` from `scope.rs` into a new `crates/giwri-domain/src/reserved.rs` (**the array only; a later plan may add named constants beside it**), exported from domain's `lib.rs`; … the `giwri-definition` `lib.rs` keeps its `pub use` of it". The two plans now name the same file, the same array, the same re-export, and each treats the other's addition as the one it does not make. The one direction neither states is P46.

---

## New findings

### P43 — the case-folding specimen's expected answer contradicts the relation's own rule 3 — **major**

Phase 1, the relation's case list, last row:

> case-folding specimen (`exclude = ["target/"]`, node `Target` → `Unmapped`)

The row states its `Capture` in full — one exclude, no `include` — so `include` is absent, and the Design's rule 3 is "`include` absent (the whole-root default) → `Included`". Rule 2 does not fire: containment is exact segment-prefix comparison over canonical strings (`crates/giwri-definition/src/path_overlap.rs:34-52`, `related`/`contains`, byte equality and `starts_with`), with no case folding anywhere in `path_overlap.rs` or `scope.rs`, which is the very point the specimen exists to pin. So `Target` is not covered by `target/`, `include` is absent, and the relation answers `Included`. `Unmapped` is only reachable through rule 7, which requires an `include` the row does not give it.

Today's walk agrees with `Included`, not with the row: `CaptureBoundary::participation` (`crates/giwri-engine/src/capture_walk.rs:269-291`) returns `Take` when no exclude covers and `self.capture.include.as_ref()` is `None`.

This is the one place in the plan where a phase-1 expected value points the wrong way across the slice's own premise. `Included` and `Unmapped` are not two spellings of one answer — they map to `Take` and `Skip` — so an executor who trusts the row over the rule list writes a relation that drops a node the whole-root default captures, which is a captured-tree change. The `*(guard)*` items would catch it, but the plan's tests should not disagree with the plan's rules; that is what they are there to fix in the code.

**Recommendation: fix** — spell the row's grant so the expected value follows from it. Options:

1. **Give the row an include**: `include = ["src/"]`, `exclude = ["target/"]`, node `Target` → `Unmapped`. Keeps the row's purpose (case is not folded, so a differently-cased node is not the excluded one) and keeps the answer that distinguishes rule 7 from rule 2.
2. **Keep the whole-root grant and fix the answer**: `exclude = ["target/"]`, node `Target` → `Included`. Also true, and it pins case-sensitivity against the *exclude* rather than against the include, which is the sharper demonstration — an exclude that misses means the node is still captured.
3. **Reject** on the reading that the row inherits the preceding row's grant. Not defensible: every other row that depends on the include state says so (`include` absent, `include = []`, "include equal / contains"), and this one states an `exclude` instead, which reads as the whole capture.

Option 2, narrowly. The specimen is about an exclude that does not match; the answer that shows it did not match is the one the whole-root default gives, and it needs no second pattern to state. Option 1 is equally correct if the executor wants the `Unmapped` arm exercised here rather than in the "nothing said" row that already exercises it.

### P44 — no selection narrows the empty grant, and the golden table asks for one — **minor**

Phase 1, engine golden table: "over the grant shapes the Design names, each crossed with **no selection and one narrowing selection**". The Design names six grant shapes: whole-root, empty, includes only, excludes only, both, nested exclude. All six are expressible in today's `Capture` (`crates/giwri-definition/src/project.rs:72-76`, `include: Option<Vec<CapturePattern>>`, `exclude: Vec<CapturePattern>`): `None`/empty-`exclude`, `Some(vec![])`, `Some(..)`/empty-`exclude`, `None`/non-empty-`exclude`, both non-empty, and an exclude strictly inside an include. And the row shape is constructible from the surfaces the plan names: `CaptureBoundary::new` (`capture_walk.rs:255`) and `RefinedBoundary::new` (`:317`) are both `pub const fn` taking `&Capture`, `Boundary::participation` is the trait method, and that file's own test module already builds `Capture { include, exclude }` literals and `CapturePattern`s through a `fn pattern(value: &str)` helper (`:969-971`, used at `:1001`, `:1060`, `:1105`, `:1137-1141`, `:1189`).

"One narrowing selection" is well defined for five of the six. It is not for the empty grant (`include = Some(vec![])`): that grant admits nothing, so no selection is narrower than it — the only selection with the same extent is the empty one, which is equal, and every selection carrying an include is a *widening* attempt, the kind `validate_refinement` refuses before a `RefinedBoundary` is ever built. The executor therefore has to invent a pair the phrase does not describe.

The row is still worth having — it pins that `Excluded` absorbs whatever the selection says — so this is a wording fix, not a deletion.

**Recommendation: fix** — "each crossed with no selection and one selection carrying an include (which narrows wherever the grant admits anything; over the empty grant the pair pins that the grant's refusal absorbs it)". Alternatively name the six selections explicitly, which round 4's P38 also allowed for.

### P45 — the grep item's arithmetic counts spellings and compares them with lines — **minor**

Phase 4, the clause the round-4 fold added: "on the `0.4.0` tree the same grep returns 74 lines, so **the drop is the slice's six imports**".

74 is right — I ran `grep -rn '"\.giwri"\|"\.giwri/\|"\.git"\|"\.git/' crates/*/src` and counted 74 lines. But the six genuine spellings sit on **five** lines, because `crates/giwri-definition/src/scope.rs:32` carries two of them on one:

```
pub const ENGINE_RESERVED_CAPTURE_SEGMENTS: [&str; 2] = [".giwri", ".git"];
```

The other four are `crates/giwri-domain/src/authority.rs:95`, `crates/giwri-engine/src/git_provenance.rs:554`, `crates/giwri-engine/src/publish.rs:2240` and `crates/giwri-lore/src/lore_store.rs:72` — one line each, which is exactly the five-line production remainder round 4's P41 enumerated. Phase 2 removes all five from the match, and adds back the two literal definitions the item's own expected remainder permits (`ENGINE_STATE_DIRECTORY = ".giwri"` and `GIT_DIRECTORY = ".git"` in `crates/giwri-domain/src/reserved.rs`; the array is built from the two, so it contributes no third quoted line). The count after phase 2 is therefore 71, not 68.

An executor checking the item as written sees a three-line discrepancy against a criterion added so the check would be mechanical.

**Recommendation: fix** — state it in the unit the grep reports: "on the `0.4.0` tree the same grep returns 74 lines; phase 2 removes the five production lines that carry the slice's six spellings and `reserved.rs` adds the two definitions, so the run should return 71". Or drop the arithmetic and keep the enumerated remainder, which is the part that is actually checkable.

### P46 — the crate plan still records this slice as depending on it — **minor**

The Scope's sequencing sentence is now accurate in the direction its executor needs (P42). The reverse direction is stated in neither plan, and the neighbouring plan states its opposite. `origin/plans/crate-responsibilities` at `f592b2c` — its round-3 fold, written the same day as this one — still opens its `Unblocks` line with:

> `agent-plans/2026-09-17-capture-boundary-relation.md` (slice 1), which **names this plan as a prerequisite** and whose two new modules land in the crates this plan creates rather than in `giwri-definition`

Slice 1 stopped naming it a prerequisite in the round-3 fold (`81169bd`), and its two new modules are now `crates/giwri-definition/src/capture_disposition.rs` and `crates/giwri-definition/src/grammar/reserved.rs` — in `giwri-definition`, which is the crate that sentence says they do not land in. A reader who starts from the crate plan concludes slice 1 is blocked; a reader who starts here concludes it is not.

This is bookkeeping between two plans, not a defect in slice 1's own text, and slice 1 is executable exactly as written either way.

**Recommendation: defer** to the crate plan's own review line, which is active and is where the stale sentence lives (its `Does not implement` also forbids editing another plan, so the fix has to be its own). If the owner would rather close it here, one clause in the Scope — "…and that plan's `Unblocks` line, written before the decoupling, still records a prerequisite this slice no longer has" — costs nothing, but it puts slice 1's text in the business of correcting another plan's.

### P47 — the definition case list is read from two modules and has no stated home — **minor**

Design: "`giwri-definition`'s test module holds the relation's case list". Two different modules' tests then read it: the relation's table-driven tests and the `ExcludeIndex` invariant in `capture_disposition.rs`, and the agreement test, which phase 1 places "in `capture_refinement.rs`'s child test module" and which runs "for every case in the definition list".

A `#[cfg(test)] mod tests` is private to the module that declares it, so `capture_refinement::tests` cannot name an item inside `capture_disposition::tests` — the list has to be a `#[cfg(test)] pub(crate)` item (a module or a function returning the rows) for both to read it, or it is written twice. This is round 4's P37 second paragraph, which the fold's rewrite of that Design bullet did not carry over; it is in-crate and therefore an executable choice rather than an impossibility, which is why it is minor and new rather than a reopening.

**Recommendation: fix** — one clause in the Design bullet: "held as a `#[cfg(test)] pub(crate)` fixture in `capture_disposition.rs` so `capture_refinement.rs`'s child test module reads the same rows". It costs a clause and removes the only remaining question about where a named fixture lives.

---

## Questions

None. Every claim in this round is decidable against `1866f7e`, and the two numbers I did not take on trust — the seventeen-hit measurement and the 74-line grep — I re-derived from the tree.

---

## What was verified and held

All on `e6c0262` / `1866f7e`.

- **The two-table design is constructible.** Engine side: `CaptureBoundary::new(&Capture)` and `RefinedBoundary::new(&Capture, &Capture)` are `pub const fn` (`capture_walk.rs:255`, `:317`), `participation` is `Boundary`'s only method (`:239`), and the test module in that same file already constructs `Capture` literals and patterns (`:969`, `:1001`, `:1137-1141`). `(grant, optional selection, node) → Participation` is exactly `CaptureBoundary::new(grant).participation(node)` and `RefinedBoundary::new(grant, selection).participation(node)`; nothing else is needed and nothing crosses a crate boundary. Definition side: the relation's list is `(Capture, node) → NodeDisposition`, in the crate that defines both.
- **The six named grant shapes are each expressible today**, as enumerated under P44, and the definition case list does cover all six — whole-root and excludes-only in the "`include` absent" and exclude-precedence rows, empty in the `include = []` row, includes-only in the equal/contains, ancestor and "nothing said" rows, both and nested-exclude in "a narrower exclude inside an include". The Design's claim that the engine table covers every shape the definition list covers is satisfiable as written.
- **The measurement's arithmetic reconciles.** 6 genuine + 3 template + 8 false positives = 17, identical to round 4's re-derivation under `scripts/rules-check.sh`'s own region rules. I re-confirmed each false-positive class on the tree: `self.git` at `crates/giwri-engine/src/capture.rs:339` and `:361` (2); `registry.giwri` at `crates/giwri-lore/src/lore_store.rs:1062`, `crates/giwri-store/src/durable_content_index.rs:25`, `crates/giwri-store/src/durable_registry.rs:120` and `:136` (4); the sibling names at `crates/giwri-engine/src/publish_mutation.rs:86` and `crates/giwri-engine/src/runtime_cache_reclamation.rs:951` (2).
- **The `PROJECT_MANIFEST` re-export is gone from every statement, not only from Design.** Two occurrences of the name survive in the plan: the Design clause that says `documents.rs` keeps it as its only home, and the round-4 history entry. No checklist item names it. `crates/giwri-definition/src/grammar/documents.rs` remains its one definition and `scripts/rules-check.sh:369` remains the one diagnostic naming that path.
- **The grep remainder claim holds** on every part but its arithmetic: 74 lines today, six of them in `crates/giwri-definition/src/ritual/tests.rs` (`:250-253`, `:256`, `:257`), five more in production (P45), the rest under `#[cfg(test)]`.
- **Layout (step 10).** `## Review history` is the last of four H2s (`## Design`, `## Implementation checklist`, `## Non-goals`, `## Review history`). Nothing above it matches the residue lexicon — no finding id, question id, `[Rr]ound [0-9]+`, `round-[0-9]+`, `.review/` path, or the literal "Review history"; I ran the lexicon over the stripped text and it is clean. The `**Date:**` line's "after rounds 1 to 4" is the repository's metadata convention and does not match the lexicon. Non-goals' "that is a finding against this slice's premise" is an instruction to the executor, as it has been for three rounds.
- **Checklist (step 10).** Thirty unticked items, none ticked, across five headed phases (0 through 4). Every item is an action on this repository; every item is executable in the order it appears — phase 0 writes the doc section the deferred entry's prerequisite requires before anything moves, phase 1's tests are red against the tree except the four `*(guard)*` items, phase 2 makes them green, phase 3 documents, phase 4 validates. The four guards (`:60`, `:61`, `:62` inline, `:70`) are each on an assertion that holds on `1866f7e`, and the phase-1 preamble still says what the label means. The only cross-plan item is the parent's slice table, which this plan owns.
- **`Participation` still has exactly one consumer outside its file** (`crates/giwri-engine/src/lib.rs:351`), so the retirement is still contained.
- **The relation still reproduces today's `participation` on every rule**, and `conjoin` (`capture_walk.rs:335-341`, Skip-wins / Take∧Take→Take / else Traverse) is still the same function as the Design's four-state rule under `Skip ↔ {Excluded, Unmapped}`.
- **The parent plan agrees with the slice** after the fold's one-line edit: its slice table row 1 gives slice 1 "the engine-reserved half of decision 2's reserved grammar (home in `giwri-domain`, re-exported through `grammar/reserved.rs`)", and decision 2 itself names only `ENGINE_RESERVED_CAPTURE_SEGMENTS` and the project-reserved set slice 2 owns.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 3 → 1 → 1 → 1 → **0**. The first round with none. P37, the last blocker, closed by the option round 4 recommended, and nothing structural replaced it. |
| **New findings per round, all severities** | 12 → 9 → 13 → 8 → **5**, and none blocking. The two majors are a wrong expected value in one test row and one unreplaced clause. |
| **Second-order share** | **3 of 5** (P44, P45, P47 cite text `e6c0262` wrote). P43 has been in the plan since `eff677d` and is the first round-1 text to be found wrong; P46 cites another plan's fold. 60%, down from 75%. The two reopenings are a different failure — not text the fold wrote, but text it did not rewrite. |
| **Checklist item count** | 28 → 32 → 31 → 30 → **30**. Stable for the first time, and inside the ~30-item slice guidance. |
| **Premise failures** | None. Every round-4 number I re-derived reproduced: the 74-line grep, the six `ritual/tests.rs` lines, the seventeen hits and their three classes. |
| **Findings per decision** | *"One shared case list"*: 4 across rounds 1–4, **0 now** — the two-table split closed it, exactly as decoupling closed the crate prerequisite and deletion closed the `rules-check.sh` rule. No decision in the plan is accreting findings. *The reserved-grammar half*: 2 (both reopenings), and both are one bullet. |
| **Unmeasured premises** | Zero, for the second round running. |

**Recommendation: freeze and execute.**

The bar the owner set is met: there is no blocking finding, and for the first time no decision in the plan is under review — every finding this round is a clause, a row, or a fixture's address. Signals that were moving the wrong way have all turned: new findings down for the second round, checklist count flat, second-order share below round 4's, no premise failure in three rounds, and the four-finding decision that motivated round 4's brief produced none.

What remains is a seven-clause pass that needs no round to confirm, because each item is checkable at the point of edit:

- **Two clauses in one bullet.** P35 and P40 are the `Does not implement` copies of the two sentences the fold fixed in Design. The Design wording already exists; the edit is to copy it. This is the round's one pattern worth naming to whoever folds it: the previous fold verified and rewrote the sentence each finding quoted *first*, and missed the second instance each finding named in its last paragraph. A grep for the corrected phrase across the whole plan before recording the transition would have caught both.
- **One test row.** P43 is the only finding with execution consequences, and it is a two-token edit either way.
- **Three clauses.** P44 names the selection, P45 states the count in lines, P47 gives the case list a `pub(crate)` home.
- **One deferral.** P46 belongs to the crate plan's review line.

A sixth round would consume a fold and a review to confirm six clauses whose correctness is established in this file. Execution is the cheaper reviewer from here, provided the seven edits are applied before phase 1 begins rather than discovered in it — P43 in particular, because it is the one place where following the plan literally produces a captured-tree change the slice forbids.
