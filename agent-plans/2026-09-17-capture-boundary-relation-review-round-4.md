# Plan review round 4 — `agent-plans/2026-09-17-capture-boundary-relation.md`

**Plan:** `agent-plans/2026-09-17-capture-boundary-relation.md` ("one Capture boundary relation, one reserved grammar")
**Snapshot:** `532b7e3` ("docs(plan): the parent's slice table follows slice 1's decoupling"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. `532b7e3` is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`. `agent-plans/2026-09-17-crate-responsibilities.md` is read at `origin/plans/crate-responsibilities` as context only; the plan no longer depends on it.
**Round:** 4. Prior rounds: round 1 on `eff677d` (12 findings, 2 questions), round 2 on `60b2f88` (12 of 12 resolved, 9 new), round 3 on `19a3754` (21 of 21 resolved, 13 new). The fold is `81169bd` + `532b7e3`.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — 34 of 34 prior findings `resolved`, 0 reopened; 8 new findings (1 blocking, 2 major, 5 minor).

The fold took round 3's recommended option 1. The decoupling is clean: every path, crate name and module name above the cut exists on `1866f7e`, and no `giwri-ritual`, `giwri-grammar` or `vocabulary` residue survives. The blocker and the three placement findings it caused are gone with it, and the reserved-grammar half is quiet for a second round.

What this round found is concentrated in two places the fold rewrote and one it did not re-read. The recorded measurement for the future `rules-check.sh` rule now contradicts its own arithmetic about the `giwri init` template (P35). And "one shared case list", the fixture mechanism this plan has carried since round 1, cannot span the crate boundary the fold just moved the golden table across (P37) — the fourth finding against that one decision, which is what makes it the decision to name rather than patch again.

---

## Prior findings

### P1–P21 — **all confirmed still resolved**

Round 3 closed P1–P21 against inspected text. I re-checked the mechanics each turns on, on `1866f7e`, and each still holds after the decoupling:

- **P1** — `crates/giwri-domain/src/reserved.rs` is still the home; `crates/giwri-domain/src/path.rs`'s `from_canonical_static(&'static str)` is `pub(crate)` and `crates/giwri-domain/src/authority.rs:95` calls it in the same crate, so a `const … : &str = ".giwri"` substitutes there.
- **P2, P13** — moot by deletion; the `rules-check.sh` extension is still out of the slice. The only `rules-check.sh` checklist item is phase 4's run over the edited docs.
- **P3** — the qualification and the two pre-checks are unchanged: `capture_refinement.rs:214-220` (`SourceExcluded`) fires before `grant_reaches` at `:221`, and `:233-239` (`IncludeExcluded`) before `grant_authorizes` at `:239`.
- **P4** — rule 2 still reads "the **first** such exclude in authored order"; `project.rs:163-176` is `exclude.iter().find(…)`, and the two-covering-exclude specimen is still phase 1's.
- **P5** — the golden table's literal-expected-value shape survives. Its placement moved (P27 resolved); the fixture it indexes is P37.
- **P6, P8** — the ordered rule list and the `covers` relocation are unchanged in substance.
- **P7** — both `lib.rs` edits are named and both target crates exist: `crates/giwri-engine/src/lib.rs:351` is where `Participation` is re-exported today, and `crates/giwri-definition/src/lib.rs` is where the three new exports go.
- **P9** — the `DEFERRED.md` choreography is intact and in order: phase 0 leaves the status `Pending` and quotes the prerequisite, phase 2 strikes the **Until then** clause, phase 3 flips to `Completed`. The entry at `DEFERRED.md:490` still carries exactly those three sentences, and its first named option is still "lift a pure relation into `giwri-definition` and have the walk compose it with its descent policy", which is what the Scope claims to close.
- **P10** — the four remaining `*(guard)*` items pass on `1866f7e`; the fifth, mislabelled one is gone with P24.
- **P11** — re-run below under step 10; still clean.
- **P12, P16** — the nested `if let NodeDisposition::Excluded { by: ExcludeIndex::Authored(i) }` is in both the Design bullet and the phase-2 item; `project.rs:187-190` still types `exclude` as `CapturePattern`, so `capture.exclude[i].clone()` reproduces `swallowing_exclude`'s value and the message byte-identically.
- **P14, P19** — the template count is three everywhere above the cut, and the eight/seventeen arithmetic reconciles exactly (measured below). One clause of the same sentence is now false for a different reason (P35).
- **P15** — the agreement test is placeable: `capture_refinement.rs`'s `#[cfg(test)] mod tests` opens at `:258`, a child of the module defining both predicates.
- **P17** — both public-surface edits are named, and the route chosen is now deletion rather than repointing (P29).
- **P18, P31** — the phase-4 grep carries all four alternatives and matches neither sibling literal.
- **P20, P34** — the `reserved_name_policy.rs:11` claim is true again on this tree: the import is `use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;`, `crates/giwri-definition/src/lib.rs:92-94` re-exports the array, and the plan's phase-2 item keeps it at that path.
- **P21** — the parent's history note is unchanged and still correct; `532b7e3` updates only the slice table's two crate-name phrases.

### P22 — `useless_narrowing` in one crate, the relation in another — **resolved**

By decoupling, which was round 3's recommended direction taken in its cheapest form. Both sites are now in one crate on the tree as it stands: the relation is `crates/giwri-definition/src/capture_disposition.rs` (Scope, Design, phase 1, phase 2 all agree), and `Capture::useless_narrowing` is `crates/giwri-definition/src/project.rs:114-139`. No dependency direction is crossed, so no layering law bites. The Scope's remaining sentence about the crate plan is a sequencing note, not a dependency: "if `agent-plans/2026-09-17-crate-responsibilities.md` lands first, its module table re-points this slice's two new modules exactly as it re-points the other 27." I counted that table: `giwri-domain` 2 modules, `giwri-grammar` 16, `giwri-ritual` 9 — 27 exactly.

### P23 — `capture_refinement.rs` filed under the wrong crate — **resolved**

The phase-1 headings now read `giwri-definition` (`capture_disposition.rs`, new), `giwri-definition` (`capture_refinement.rs`, `project.rs`), `giwri-domain` (`reserved.rs`, new) and `giwri-definition` (`grammar/reserved.rs`, new), and `giwri-engine` (`capture_walk.rs`). Every one of those files is on the tree at that path (`crates/giwri-definition/src/capture_refinement.rs`, `crates/giwri-definition/src/project.rs`, `crates/giwri-definition/src/grammar/`, `crates/giwri-engine/src/capture_walk.rs`).

### P24 — the template guard guards nothing — **resolved**

By deletion of the item and of the claim, which was the option the finding's second half allowed for ("if the answer to the file's doc comment is 'the comment is about the stanzas, not the prose', say so"). The fold went further and left the template entirely alone. I checked the three statements the brief asks to reconcile and they agree:

- **Scope**: "every production *code* spelling in the workspace is an import" — italicized *code*, and Design line 39 defines it: "The single-spelling claim is about code that *acts* on the name; the template does not."
- **Design**: "**The `giwri init` template is prose and stays as written.**" `Does not implement` adds "any edit to the `giwri init` template's prose"; Non-goals repeats "no template edit". No `init_command.rs` item survives in any phase.
- **Phase 4's grep**: "the template's prose spellings carry no quote character and are outside this check by design." Verified character by character. `crates/giwri-cli/src/init_command.rs:46` opens `r#"# giwri project configuration.`; the three spellings are at `:67` (`# root participates. GIWRI's own engine state under .giwri/ is always`), `:68` (`# excluded, unconditionally, and Git's .git/ administrative state is never`) and `:95` (`#                                under .giwri/ is created on first use)`). `grep -c '"'` over those three lines returns 0. Every alternative in the phase-4 pattern begins with `"`, so none of the three can match.

The `DEFERRED.md` measurement is where the agreement breaks, and that is P35 — a new finding against the fold's new clause, not a failure of P24's fix.

### P25 — "two comment lines" where everything else says three — **resolved**

By deletion of the item that said it. No occurrence of "two comment lines" survives; the two places that still count the template say "three".

### P26 — the manifest-name analogy is not on the tree — **resolved**

The sentence is gone. `starter_configuration` still interpolates only `{SCHEMA_VERSION}`, `{id}` and `{name}`, and `PROJECT_MANIFEST` is still used only at `init_command.rs:173` for a path join, so the claim the finding disproved is no longer made. Its replacement makes a different claim about `rules-check.sh` which is true only of Rust comments (P36).

### P27 — the golden table filed in a crate that cannot construct its inputs — **resolved**

The item moved under the `giwri-engine` (`capture_walk.rs`) heading and now says "recorded as a literal expected value in `capture_walk.rs`'s test module". That is the right crate: `Participation` (`capture_walk.rs:217`), `CaptureBoundary` (`:248`), `RefinedBoundary` (`:309`) and `conjoin` (`:335`) are all private-or-crate items of `giwri-engine`, and `conjoin` is already called directly from that file's own test module at `:1161-1180`. The placement is settled. What it cannot reach from there is the shared case list, which is P37.

### P28 — `pub(crate)` on the predicates with no consumer — **resolved**

Design now reads "The predicates keep their private visibility; the agreement test lives in `capture_refinement.rs`'s existing child test module, which can name them", and the phase-1 item reads "in `capture_refinement.rs`'s child test module against the private predicates". Both `grant_reaches` (`:166`) and `grant_authorizes` (`:193`) are plain `fn`, and `mod tests` at `:259` is their child, so no visibility change is needed and none is asked for.

### P29 — the `giwri-lore` re-export survives with no production consumer — **resolved**

The fold took the finding's primary recommendation: Design says the constant "and the re-export are deleted and the test sites import from `giwri_domain`", and phase 2 says "delete `lore_store.rs`'s constant and `giwri-lore`'s re-export of it, and point its test-region users at `giwri_domain`". I enumerated every occurrence of the name on `1866f7e` and confirmed the route compiles:

| site | line | region |
| --- | --- | --- |
| definition | `crates/giwri-lore/src/lore_store.rs:72` | production |
| re-export | `crates/giwri-lore/src/lib.rs:54` | production |
| consumer | `crates/giwri-lore/src/lore_store.rs:1113` | after `#[cfg(test)]` at `:1101` |
| consumer | `crates/giwri-lore/src/lore_store.rs:1128` | after `#[cfg(test)]` at `:1101` |
| consumer | `crates/giwri-lore/src/lore_store.rs:2149` | after `#[cfg(test)]` at `:1101` |
| consumer | `crates/giwri-cli/src/ritual_command.rs:1505` | after `#[cfg(test)]` at `:945` |
| consumer | `crates/giwri-cli/src/error_code.rs:935` | after `#[cfg(test)]` at `:261` |

Five consumer sites, exactly as round 3 recorded, and every one of them is in a test region — none is production after all. `lore_store.rs`'s own production code does not use the constant: the only other `".giwri"` literal anywhere in that file is the definition itself, and the durable root is composed from `EnginePrivateRoot` instead, which is what the test at `:1110-1116` asserts. So `giwri-lore` still compiles with the constant deleted. Both crates that hold the five sites already depend on the destination: `crates/giwri-lore/Cargo.toml` and `crates/giwri-cli/Cargo.toml` each name `giwri-domain`.

One consequence the fold does not name, and does not need to: deleting the constant deletes `the_engine_state_directory_is_the_reserved_subtree`, the pin that the lore spelling equals the domain one. Phase 1's domain item carries the same assertion (`EnginePrivateRoot::giwri_state()` equals `ENGINE_STATE_DIRECTORY`), so nothing is lost.

### P30 — one sibling spelling named, conclusion attributed to the wrong section — **resolved**

Both halves. Design now names "the sibling names `.giwri-publish.` and `.giwri-reclamation.lock`" — `crates/giwri-engine/src/publish_mutation.rs:86` and `crates/giwri-engine/src/runtime_cache_reclamation.rs:951` — and ends with the conclusion itself: "so a rule for the reserved names needs a match mode of its own beside the manifest name's". The phase-3 item's "the measurement from Design and its conclusion" is therefore satisfiable from Design alone.

### P31 — the `".git/` alternative — **resolved**

The grep is `grep -rn '"\.giwri"\|"\.giwri/\|"\.git"\|"\.git/' crates/*/src`, all four alternatives present. I ran it: 74 lines today, up from the 62 round 3 measured, the twelve new ones being the `".git/` spellings round 3 listed as the reason to restore it. Of the 74, eleven are outside any `#[cfg(test)]` region (enumerated under step 10 below), and six of those eleven raise P41.

### P32 — the grep cannot see the template — **resolved**

The phase-4 item states it: "the template's prose spellings carry no quote character and are outside this check by design". Verified above under P24.

### P33 — `covers`'s visibility stated and then unstated — **resolved**

Design states it flatly with no hedge: "**`covers` moves beside `capture_containment` in `path_overlap.rs`** as a `pub(crate)` pattern-versus-pattern predicate". `pub(crate)` is correct and sufficient. `covers` is defined at `capture_refinement.rs:141` and every call is in that same file — `:150` (`reachable_from`), `:197` (`grant_authorizes`), `:214` and `:233` (the two pre-checks). After the move its consumers are `capture_refinement.rs` and the new `capture_disposition.rs`, both in `crates/giwri-definition/src/`. Nothing outside the crate names it: the only other `covers` in the workspace is `crates/giwri-sandbox/src/spec.rs:179`, an unrelated `&str`-over-`&str` predicate with its own four call sites in the same file.

### P34 — the `reserved_name_policy.rs` claim invalidated by the rename — **resolved**

The claim is true on the tree the plan is now written against, and the sentence cites the line: "`lib.rs` keeps `ENGINE_RESERVED_CAPTURE_SEGMENTS` at its current public path, so `reserved_name_policy.rs:11` compiles unchanged." `crates/giwri-engine/src/reserved_name_policy.rs:11` is `use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;`, and `crates/giwri-definition/src/lib.rs:91-93` re-exports the array from `scope`; keeping that re-export while sourcing the constant from `grammar::reserved` leaves the import untouched.

---

## New findings

### P35 — the recorded measurement says the template's three spellings are invisible to the match that counts them — **major**

Design, "What holds the single spelling":

> seventeen production hits under a substring match, eight of them false positives of three shapes (`self.git`; `registry.giwri`; the sibling names `.giwri-publish.` and `.giwri-reclamation.lock`); **three prose spellings inside one raw string that no line-oriented match sees**; and one existing manifest-name fixture …

The two halves of that sentence cannot both be true, and I measured which one is. Applying `scripts/rules-check.sh`'s own production-region rule — `production_region()` cuts at the first line beginning `#[cfg(test)]`, `is_production_file()` drops `*/tests.rs` — and searching for `.giwri` or `.git` as substrings gives exactly seventeen occurrences:

| shape | sites | count |
| --- | --- | --- |
| false positive `self.git` | `crates/giwri-engine/src/capture.rs:339`, `:361` | 2 |
| false positive `registry.giwri` | `crates/giwri-lore/src/lore_store.rs:1062`, `crates/giwri-store/src/durable_content_index.rs:25`, `crates/giwri-store/src/durable_registry.rs:120`, `:136` | 4 |
| false positive, sibling names | `crates/giwri-engine/src/publish_mutation.rs:86`, `crates/giwri-engine/src/runtime_cache_reclamation.rs:951` | 2 |
| genuine spelling | `crates/giwri-definition/src/scope.rs:32` (twice), `crates/giwri-domain/src/authority.rs:95`, `crates/giwri-engine/src/publish.rs:2240`, `crates/giwri-lore/src/lore_store.rs:72`, `crates/giwri-engine/src/git_provenance.rs:554` | 6 |
| **template prose** | `crates/giwri-cli/src/init_command.rs:67`, `:68`, `:95` | **3** |

8 + 6 + 3 = 17. The count the plan records is the count *with* the template lines in it; drop them and it is fourteen. So a line-oriented substring match sees all three, and the clause that says nothing sees them is false — and it is false in the direction that matters, because it tells the future rule's author the template is a blind spot when in fact it is the opposite: three lines of TOML comment prose inside a Rust raw string that a substring rule will flag and that no existing mask removes (P36). The same inversion is in `Does not implement`: "the template spells the names inside one raw string a line-oriented rule cannot see."

This is not academic. The measurement exists for one purpose — so that whoever writes the deferred rule does not have to re-derive it — and phase 3 copies it verbatim into `DEFERRED.md`. A rule author told "the template is invisible" will write a rule that fires three times on prose and will discover why only after running it.

**Recommendation: fix.** Three options:

1. **State what is true.** "…three prose spellings inside one raw string, which a substring match *does* see and which no existing comment mask removes — the reason a reserved-name rule needs a prose exemption the manifest-name rule does not." This preserves the seventeen and makes the two-match-modes conclusion stronger rather than weaker, because the template is now a second reason the rule needs a mode of its own.
2. **Re-scope the measurement to the quoted-literal match** the phase-4 grep actually uses, and record fourteen with the template as a separately-stated blind spot of that narrower mode. Truthful, but it throws away the number that tells the rule author what a naive rule costs, and it makes the `Does not implement` "two match modes" conclusion harder to see.
3. **Reject** on the grounds that the sentence is about the rule and not about this slice. Not defensible: the slice's phase-3 item copies it into `DEFERRED.md` as the record, and `CLAUDE.md`'s deferred-entry convention is that the entry states what was measured.

Option 1. It is the smallest edit *and* the one that makes the recorded conclusion load-bearing — the repository's preference is measured rather than assumed, and the measurement here is right while its gloss is wrong.

### P36 — the masking precedent does not reach the template's lines — **minor**

Design, immediately above: "the file's own test doc records that the template cannot be assembled from the grammar constants; **the manifest-name rule already treats comments as prose by masking them**." The second clause is offered as the tree's existing answer to "why is prose exempt". It is true, and it does not cover this case.

`scripts/rules-check.sh`'s `mask()` (`:294` onward, documented at `:284-293`) is a lexical Rust-comment mask: "A `//` opens a comment only at line start or after whitespace, `/* … */` spans are stripped across lines". The three template lines are TOML `#` comments inside a Rust raw string literal — Rust *code* to any lexical mask — and `mask()` leaves them untouched, which is why they appear among P35's seventeen. The rule's file set is every `*.rs` (`any_crate_source`, `:240-245`) and `init_command.rs` is a production file, so the template is in scope and simply does not contain `giwri.toml` to trip on.

The precedent the sentence leans on therefore establishes the opposite of what it is used for: the existing mask is exactly what a reserved-name rule could *not* reuse.

**Recommendation: fix** — replace the clause with the true one, which is that the template's spellings are prose by intent and that no existing mask recognizes them, so the exemption is review's and not the rule's. This is the same edit P35's option 1 makes, one sentence earlier.

### P37 — "one shared case list" cannot be read from two crates, and two checklist items require it — **blocking**

The fixture mechanism this plan has carried since round 1 is a single case list that every test reads. After the fold it is asked for from two crates:

- phase 1, `giwri-definition` (`capture_disposition.rs`, new): "table-driven relation tests over **one shared case list**".
- phase 1, `giwri-engine` (`capture_walk.rs`): "golden table for the walk: for every grant × selection × node case **in the shared list**, today's `Participation` answer is recorded as a literal expected value in `capture_walk.rs`'s test module".
- phase 1, `giwri-engine` (`capture_walk.rs`): "a `RefinedBoundary` over any grant × selection pair **from the shared list** never answers `Unmapped` (exhaustive)".

A `#[cfg(test)] mod tests` in `giwri-definition` is not compiled when `giwri-definition` is built as a dependency of `giwri-engine`; nothing in it is nameable from another crate at any visibility. There is no escape hatch on this tree: no crate in the workspace declares a `[features]` table, there is no `cfg(feature = "test-support")` anywhere, and `crates/giwri-engine/Cargo.toml`'s `[dev-dependencies]` are `tempfile` plus two Linux-only fixtures — there is no dev-dependency on `giwri-definition` with a test-only feature to turn on. So both `giwri-engine` items are unexecutable as written, which is the "impossible checklist item" class §2 step 6 names.

The in-crate half is merely awkward rather than impossible, and worth saying in the same edit: `capture_refinement.rs`'s test module cannot path to `capture_disposition::tests` either, because `mod tests` is private to its own module. The list has to be a `#[cfg(test)] pub(crate)` item — a module or a function — for the two `giwri-definition` tests to share it.

This is the fourth finding across the review line against one decision (P5 in round 1 shaped it into literal expectations, P27 in round 3 moved the table that reads it, and P38 below is the second this round), which is the point §2 asks the reviewer to question the decision instead of patching it again. So:

**Recommendation: fix, by dropping the cross-crate half of the claim.** Options:

1. **Two lists, one shared *vocabulary*.** `giwri-definition` keeps the shared case list for the relation, the `ExcludeIndex` invariant and the agreement test — all three are in-crate — and `capture_walk.rs` carries its own literal table of grant × selection × node rows with today's `Participation` answers. Nothing pins them equal, and nothing needs to: the engine table's whole job is to record *today's* behaviour and prove the new relation reproduces it, so it is a golden record, not a second statement of the rule. The plan says which cases it must contain rather than which list it reads. This is also what `capture_walk.rs:1161-1180` already does for `conjoin`.
2. **Lift the list into production.** A `pub` fixture module in `giwri-definition` readable from both crates. Rejected: it is test data on the public surface of a definition crate, it must then be covered by the 100% function gate, and it is exactly the "surface nothing consumes" the fold accepted when it deleted the lore re-export under P29.
3. **A `test-support` feature** on `giwri-definition`, enabled by `giwri-engine`'s dev-dependency. It works, and it introduces the workspace's first crate feature and a second compilation configuration for one fixture in one slice. Disproportionate.

Option 1. The DEFERRED entry's third option — "keep both and pin them together with a table-driven agreement suite over one shared case list" — is the route this slice explicitly did *not* take; it took the first option, lifting one relation, and once there is one relation the engine side needs a golden record rather than a shared statement. Saying so costs two clauses and removes the only unexecutable items in the plan.

### P38 — the shared list's rows are node-level; two items index it by grant × selection — **major**

Independently of where the list lives, the list phase 1 defines and the list phase 1 reads are not the same list. The defining item enumerates rows of one `Capture` and one node — "exclude precedence …; `include` absent → `Included` for every node no exclude covers; `include = []` → `Excluded { by: EmptyGrant }` …; proper ancestor of an include → `Traverse`; nothing said → `Unmapped`" — which is the signature the Design fixes: `disposition(capture: &Capture, node: &CapturePattern) -> NodeDisposition`. There is no selection in it.

Both `giwri-engine` items then read it as pairs: "for every **grant × selection × node** case in the shared list" and "any **grant × selection** pair from the shared list". A `RefinedBoundary` needs two `Capture` values (`capture_walk.rs:309-324`), and the relation's cases supply one.

So even with P37's option 1 taken, the executor has to invent the second dimension: which selection is paired with which grant, and whether the golden table is the cross product of the list with itself or a separately enumerated set. That is the load-bearing evidence for the slice's central no-behaviour-change claim, and it is the one phase-1 item whose contents are not specified.

**Recommendation: fix** — say what the engine table's rows are. The cheapest statement that is also the strongest is the cross product: every grant in the relation's list × every grant in it again as a selection × every node, which is exhaustive by construction, small (the list is roughly a dozen rows), and makes "a `RefinedBoundary` never answers `Unmapped`" a genuinely exhaustive claim rather than a sampled one. If that is too many rows, name the pairs instead — but name them.

### P39 — `grammar/reserved.rs` re-exports `PROJECT_MANIFEST`, and phase 1 pins the second path — **minor**

Design: "**`grammar/reserved.rs` in `giwri-definition` re-exports them** beside `PROJECT_MANIFEST` from `grammar::documents`". Phase 2 is explicit that this is a re-export and not merely adjacency: "re-export the three from `giwri_domain` **and `PROJECT_MANIFEST` from `grammar::documents`**". Phase 1 then asserts it: "`PROJECT_MANIFEST` is the same item through both paths."

That creates a second public path to a constant whose entire purpose is to have one. `crates/giwri-definition/src/grammar/documents.rs:10` defines it; `crates/giwri-definition/src/grammar/mod.rs`'s doc calls the module "the single home of the authored surface's vocabulary"; and `scripts/rules-check.sh:369` refuses a re-spelling with the message "import `giwri_definition::grammar::documents::PROJECT_MANIFEST`" — one path, named in the diagnostic. After this slice `giwri_definition::grammar::reserved::PROJECT_MANIFEST` is a second one the diagnostic does not name.

This is the objection the fold itself accepted one bullet earlier, when it deleted `giwri_lore::ENGINE_STATE_DIRECTORY` on the reasoning that a re-export "leaves a second public path to a name whose whole point in this slice is to have one, and it is the path a future reader is likeliest to import by accident, because it is the one that is already there" (round 3's P29, which the fold took). The plan now applies that rule to lore's name and the opposite rule to the manifest's, in the same section.

**Recommendation: fix** — drop the `PROJECT_MANIFEST` re-export and the phase-1 assertion that pins it. "Beside" is already true without it: `grammar/reserved.rs` and `grammar/documents.rs` are sibling modules of one family, which is all the Design's stated reason ("an authored-surface reader finds the whole reserved vocabulary in the authored-grammar family") requires. If the re-export is kept deliberately, say why the manifest name may have two paths and the engine-state name may not.

### P40 — `registry.giwri` is not a `.git` false positive — **minor**

`Does not implement`: "the existing literal rule is a substring matcher whose **extension to `.git`** trips on `self.git` and `registry.giwri`". `registry.giwri` contains no `.git` — the characters after the dot are `g`, `i`, `w` — so it is tripped by extending the matcher to `.giwri`, not to `.git`. The two shapes belong to different names, which is precisely the distinction the sentence is drawing when it concludes that "the two name classes need two match modes".

Small, and it is in the clause a future rule author reads first.

**Recommendation: fix** — "whose extension to the reserved names trips on `self.git` (`.git`) and `registry.giwri` (`.giwri`)", or drop the parenthetical attribution.

### P41 — six of the phase-4 grep's expected remainder are in a test file with no `#[cfg(test)]` in it — **minor**

Phase 4: "→ only `crates/giwri-domain/src/reserved.rs` and test regions". I ran the grep on `1866f7e`: 74 lines, of which eleven fall outside any `#[cfg(test)]` marker:

```
crates/giwri-definition/src/ritual/tests.rs:250,251,252,253,256,257
crates/giwri-definition/src/scope.rs:32          → deleted by phase 2
crates/giwri-domain/src/authority.rs:95          → becomes ENGINE_STATE_DIRECTORY
crates/giwri-engine/src/git_provenance.rs:554    → becomes GIT_DIRECTORY
crates/giwri-engine/src/publish.rs:2240          → deleted by phase 2
crates/giwri-lore/src/lore_store.rs:72           → deleted by phase 2
```

Five of the eleven are the production spellings the slice converts, so after phase 2 the remainder is `reserved.rs` plus the `#[cfg(test)]` regions **plus those six**. `crates/giwri-definition/src/ritual/tests.rs` is a test file — it is pulled in by a `#[cfg(test)] mod tests;` declaration at `ritual.rs:1626-1628`, and `rules-check.sh`'s own `is_production_file()` (`scripts/rules-check.sh:181-187`, the `tests.rs | */tests.rs` case) excludes it for exactly this reason — but it contains no `#[cfg(test)]` line of its own, so an executor checking "is this hit in a test region?" by looking for the marker inside the file will not find one. This is new surface: all six are `".git/` and `".giwri/` spellings the fold's fourth alternative brought in, which is why round 3's run of the three-alternative grep did not meet them.

**Recommendation: fix** — one clause: "and test regions, including whole test-only files such as `crates/giwri-definition/src/ritual/tests.rs`". The item is the executor's substitute for a rule this slice deliberately does not write, so its pass criterion should be checkable without re-deriving the tree's file conventions.

### P42 — the crate plan performs the same constant extraction, and the sequencing sentence covers only module re-pointing — **minor**

The Scope's decoupling sentence says what happens if the other plan lands first: "its module table re-points this slice's two new modules exactly as it re-points the other 27." That is true of the modules. It is not the whole overlap. `agent-plans/2026-09-17-crate-responsibilities.md`'s D4 table now reads, in its `giwri-domain` row:

> two constants extracted from grammar-bound modules: `ENGINE_RESERVED_CAPTURE_SEGMENTS` (from `scope.rs`, into a new `reserved.rs`, re-exported by grammar at its current path)

and its D5 lists `reserved.rs` "(after slice 1)" among the vocabulary modules. So the two plans each contain an item that extracts the same constant from the same file into a new `giwri-domain/src/reserved.rs`. Whichever lands second finds the work done and its item is a no-op — recoverable, but it is the "double-homed by a fold" hazard §2's "Between rounds" step 4 asks the responder to check for, and neither plan's text says which one owns it.

The finding is against this plan because this plan is the one under review and the one whose Scope makes the sequencing claim; the fix is a clause here, not an edit there.

**Recommendation: fix** — extend the sentence: "…and the constant extraction that plan's D4 also lists is this slice's, performed once by whichever lands first." That is the honest reading — the crate plan's D4 row says "(after slice 1)" in D5, so it already treats slice 1 as the owner — and it costs one clause.

---

## Questions

None. Everything in this round is decidable by reading `1866f7e`, and the one number I could not take on trust — the seventeen-hit measurement — I re-derived from the tree under `rules-check.sh`'s own region rules and it reproduces exactly.

---

## What was verified and held

All on `532b7e3` / `1866f7e`.

- **The decoupling is complete.** No occurrence of `giwri-ritual`, `giwri-grammar` or a `vocabulary` module survives above `## Review history`; the two matches for the word "vocabulary" are "the terminal disposition vocabulary" and "the whole reserved vocabulary", both ordinary prose (and `crates/giwri-engine/src/reserved_name_policy.rs:7` already uses the word the same way). The three matches for "prerequisite" are all the `DEFERRED.md` entry's own prerequisite, which phase 0 discharges — none is a plan dependency. Every path, crate name and module name cited above the cut exists on `1866f7e`; I checked all sixteen.
- **`NodeDisposition` is justified by a same-crate collision.** `giwri_definition::Disposition` is defined at `crates/giwri-definition/src/ritual.rs:922` ("The closed terminal disposition vocabulary policy switches on") and exported from `crates/giwri-definition/src/lib.rs:82`, in the `pub use ritual::{…}` block at `:80-85`. `capture_disposition.rs` lands in the same crate and `lib.rs` would export both, so a bare `Disposition` would be a name conflict in the crate's own root. The Design's reason is exact.
- **The relation reproduces today's `participation` on every rule.** `CaptureBoundary::participation` (`capture_walk.rs:269-291`) reads excludes first and unconditionally (rule 2), returns `Take` for an absent include (rule 3), `Take` for an include that equals or contains (rule 5), `Traverse` for `ContainedBy` (rule 6) and `Skip` otherwise (rule 7). Rule 4 has no counterpart today — `include = Some([])` falls through both `any` checks to `Skip` — so `Excluded { by: EmptyGrant }` is a new distinction that maps onto an existing answer, which is what the Design claims.
- **`conjoin`'s re-derivation matches.** `capture_walk.rs:335-341` is Skip-wins, Take∧Take→Take, else Traverse; under `Skip ↔ {Excluded, Unmapped}` the Design's four-state rule is the same function, and "a `RefinedBoundary` never answers `Unmapped`" follows from Excluded absorbing Unmapped on both sides.
- **The predicate equivalences hold on the stated domain.** `grant_reaches` (`:166-173`) is `capture_containment(scope, source).is_some()` over the includes, which is rules 5 and 6 together (`Included ∪ Traverse`); `grant_authorizes` (`:193-198`) is `covers`, which is rule 5 alone (`Included`). An absent include makes both true and gives rule 3 `Included`; an empty one makes both false and gives rule 4 `Excluded`. The equivalences are exact off the exclude-covered nodes the two pre-checks remove first.
- **`Participation` has exactly one consumer outside its file**, `crates/giwri-engine/src/lib.rs:351`, so retiring it touches nothing else; `CaptureBoundary` and `RefinedBoundary` are constructed in `crates/giwri-engine/src/capture.rs` (`:768`, `:895`, `:1589`) but their `participation` method is never called from there, so the trait's return-type change is contained to `capture_walk.rs`.
- **`useless_narrowing`'s rewrite is faithful.** `project.rs:127-137` loops the includes and calls `swallowing_exclude` (`:163-176`), whose `.find` yields the first covering exclude in authored order; `read_optional_patterns` pushes in authored order with no sort. An include entry covers itself, so it can only dispose `Included` or `Excluded`, and `EmptyGrant` cannot arise inside a loop over a non-empty include set — both of the Design's unreachable-arm claims are sound.
- **Coverage of every new arm.** `NodeDisposition`'s four variants are each produced by a named phase-1 row; `ExcludeIndex::Authored` is produced by rule 2 and read in production by `useless_narrowing`'s `if let`; `ExcludeIndex::EmptyGrant` is produced by rule 4 and **not** discriminated anywhere in production — the walk maps `Excluded { .. }` to no-descent without reading `by`, and nothing formats it. That is not a dead arm for either the compiler or the coverage gate: a constructed variant is live for `dead_code`, and the construction site is an ordinary production line the rule-4 test covers. No `Display` is added, so the derive-versus-hand-written-impl rule stays out of play.
- **Checklist (step 10).** Thirty unticked items across four phases, down from 31 — the count has now fallen for two rounds running. Every item is an action on this repository. Four `*(guard)*` labels, all of which pass on `1866f7e`: the two widening specimens (the `DEFERRED.md` entry's **Until then** clause records that both exist), the existing `capture_refinement.rs` assertions and pre-check ordering, the two `inert_exclude` warnings, and the existing `capture_walk.rs`/`capture.rs` tests with their digests. The only item touching another plan, "parent plan 'Slices' table: mark this slice landed with the commit", is an action this plan performs; it has stood unchallenged for three rounds. No item names a finding, a round, or another plan's execution state.
- **Layout (step 10).** `## Review history` is the last of four H2 sections. Nothing above it carries a finding id, round number, probe label, record path or "superseded" narrative. The `**Date:**` line's "after rounds 1, 2 and 3" is the repository's metadata convention, as rounds 2 and 3 established; Non-goals' "that is a finding against this slice's premise" is an instruction to the executor.
- **The `DEFERRED.md` entry is still the one the slice closes**, at `DEFERRED.md:490`, with its first option, its prerequisite, and the **Until then** clause whose middle sentence phase 2 strikes (`capture_refinement.rs:47-53`, "The one canonical predicate over a Capture boundary lives with the walk that asks it").
- **The URL fixture the measurement cites is real**: `scripts/rules-check.test.sh:348` writes `const DOCS: &str = "https://example.com/giwri.toml";` as a case the manifest-name rule must catch, and `rules-check.sh:288` records why the mask is lexical rather than a truncation for exactly that reason.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 3 → 1 → 1 → **1**. Flat for three rounds, but the blockers are shrinking in kind: a rule that regressed a fixture, then a crate-layering impossibility, now a test-fixture mechanism that two checklist items cannot execute. This one is an editing fix, not a design change. |
| **New findings per round, all severities** | 12 → 9 → 13 → **8**. Falling, and the fall is real rather than an artifact of a smaller surface: the decoupling removed four findings' worth of surface and the round still examined the whole plan. |
| **Second-order share** | **6 of 8** (P35, P36, P37, P39, P41, P42) cite text the round-3 fold introduced or rewrote; P38 and P40 were carried across unchanged. 75%, down from 92%, still above the "roughly half" threshold for a third round. The pattern is narrower than round 3's: five of the six are single clauses the fold wrote while closing a finding, not a structural decision taken between rounds. |
| **Checklist item count** | 28 → 32 → 31 → **30**. Falling for two rounds. Comfortably inside the ~30-item slice guidance. |
| **Premise failures** | None. Every round-3 premise I re-checked held, including the two I set out to break: the seventeen-hit measurement reproduces exactly under `rules-check.sh`'s own region rules, and all five `ENGINE_STATE_DIRECTORY` consumers really are test-region, so `giwri-lore` compiles with the constant deleted. |
| **Findings per decision** | *The crate prerequisite*: 4 in round 3, **0** now — decoupling worked exactly as the deletion of the `rules-check.sh` rule did in round 2. *The `rules-check.sh` rule*: 11 across rounds 1–2, 0 since. *"One shared case list"*: P5 (r1), P27 (r3), P37 and P38 (r4) — **4 across three rounds**, past the threshold, and the one decision now accreting. *The reserved-grammar half*: 4 this round (P35, P36, P39, P40), every one a single clause rather than a decision, down from 5 in round 3 and 11 across rounds 1–2. |
| **Unmeasured premises** | **Zero.** Round 3 carried one — whether the crate plan's D4/D7 would survive review — and the decoupling removed it. Every number in the plan is now measurable on `1866f7e`, and I measured the only one that had not been independently re-derived. |

**Recommendation: another round**, with the brief naming the shared-case-list decision.

The line is converging on every signal that was moving in the wrong direction. The two decisions that carried fifteen findings between them over three rounds produced none this round, both times because the fold deleted the coupling rather than patching it. New findings are down a third, the checklist is shrinking, the unmeasured premise is gone, and no premise has failed in three rounds.

What remains is one decision and one editing pass:

- **The decision to name is "one shared case list".** It is the only thing in the plan with four findings against it across three rounds, and its third and fourth (P37, P38) are the round's blocker and one of its two majors. §2's "harden a decision it should have questioned" applies: the question is not where the list lives or what indexes it, but whether a *shared* list is the right fixture for a slice that took the DEFERRED entry's **first** option rather than its third. Once one relation exists, the engine side wants a golden record of today's answers, not a second reading of the same statement — and a golden record is naturally local to the crate that can build its inputs. P37's option 1 is that, and it closes P38 with it.
- **The rest is six clauses.** P35 and P36 are one sentence in the same Design bullet; P39 removes a re-export and the assertion that pins it; P40, P41 and P42 are a parenthetical, a clause and a clause. None touches the relation, the rules, the checklist's shape, or the reserved-grammar home.

If the maintainer takes P37's option 1 and applies the six, round 5 should be a confirmation pass with nothing structural in it, and **freeze and execute** becomes the expected recommendation there. Executing before then is defensible only if the executor is told to settle the fixture question itself, which is the thing this line has now spent three rounds discovering it should not delegate.

One process note, recorded here rather than as a finding, and it is the counterpart to round 3's. The fold's record in `## Review history` names the chosen outcome for all thirteen findings and, for the one that mattered, the reason ("the slice gained nothing behavioural from it"). §2 "Between rounds" asks for enumerated options and a reasoned choice per finding; where the fold did that — the decoupling — it produced a change that closed four findings and opened none against the decision itself. Where it recorded outcomes only — P24's template disposition and P30's measurement — it produced P35, P36 and P40. The 75% second-order share sits almost entirely on the second half of that list.
