# Plan review round 3 — `agent-plans/2026-09-17-capture-boundary-relation.md`

**Plan:** `agent-plans/2026-09-17-capture-boundary-relation.md` ("one Capture boundary relation, one reserved grammar")
**Snapshot:** `19a3754` ("docs(plan): fold slice 1 round 2 — drop the rules-check extension, take the crate plan as prerequisite"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. `19a3754` is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`. The prerequisite plan is read at `origin/plans/crate-responsibilities:agent-plans/2026-09-17-crate-responsibilities.md`, which is itself under review and is treated here as a proposal.
**Round:** 3. Prior rounds: round 1 on `eff677d` (12 findings, 2 questions), round 2 on `60b2f88` (12 of 12 resolved, 9 new). The fold is `19a3754`.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — 21 of 21 prior findings `resolved`, 0 reopened; 13 new findings (1 blocking, 2 major, 10 minor).

The fold did what round 2 recommended: the `rules-check.sh` extension is out of the slice, its measurement is recorded for a later rule, and the seven findings that stood on it close. The nine round-2 findings are all closed against text I inspected rather than against the history's claim.

Every new finding in this round comes from the *other* thing the fold did, which round 2 did not review: the plan now names `agent-plans/2026-09-17-crate-responsibilities.md` as a hard prerequisite and adopts its crate placements. Checked against that plan's D4 table and D7 dependency law, one of the three call sites the slice exists to unify cannot reach the relation at all — `Capture::useless_narrowing` lives in a crate that is forbidden to depend on the crate the relation is placed in. That is P22, and it is the only blocker.

---

## Prior findings

### P1–P12 (round 1) — **all confirmed still resolved**

Round 2 closed these against inspected text. I re-checked the six the round-2 fold touched, and spot-checked the rest against the same evidence:

- **P1** (single home) — `crates/giwri-domain/src/reserved.rs` is still the home; the mechanic P1 turned on holds: `crates/giwri-domain/src/path.rs:81` is `pub(crate) fn from_canonical_static(value: &'static str) -> Self`, callable from `authority.rs:95` in the same crate, and a `const … : &str = ".giwri"` coerces to `&'static str`. The fold's new Design sentence says exactly this.
- **P2** (substring matcher) — moot by deletion; the rule is out of the slice (P13).
- **P3** (qualified predicate equivalence) — the qualification and the two named pre-checks are unchanged in the fold (`capture_refinement.rs:214-220`, `:233-239` still fire ahead of `:221`, `:239`).
- **P4** (tie-break) — rule 2 now reads `Excluded { by: Authored(i) }` with "the **first** such exclude in authored order"; `project.rs:165-176` is `exclude.iter().find(...)`, and the two-covering-exclude specimen is still in phase 1.
- **P5** (golden table) — the golden-table shape survives the fold verbatim. Its *placement* is a new defect (P27), not a reopen: the test P5 asked for is still writable, just not in the crate the fold filed it under.
- **P6, P8** — the ordered rule list and the `covers` relocation are unchanged in substance. `covers`'s visibility is now hedged (P33).
- **P7** (`lib.rs` edits) — both are still named, with the destination crate updated: `crates/giwri-engine/src/lib.rs`'s `pub use` of `Participation` removed, `giwri-ritual`'s `lib.rs` gaining the new exports.
- **P9** (`DEFERRED.md` choreography) — phase 0 `Pending`, phase 2 strike, phase 3 `Completed`, all still present and in that order, with the new measurement entry beside the flip.
- **P10** (guards labelled) — the four existing guards keep their labels; the fold's *new* guard item is mislabelled (P24), which is the same class P10 named but a different item.
- **P11** (residue above the cut) — I re-ran the lexicon over everything above `## Review history`: three hits, all legitimate. The `**Date:**` revision note is the repository metadata convention (as round 2 established); the `Consumes` line's "(must be Complete first: …)" is a live sequencing dependency on an unlanded plan, which is what `Consumes` is for under `CLAUDE.md`, not the round-1 shape of citing a *finished* plan's status as provenance for a mechanism that already exists; the Non-goals line's "that is a finding against this slice's premise" is an instruction to the executor, not a pointer into the history. No finding id, round number, or record path appears above the cut.
- **P12** (unreachable arms) — closed by P16's nested pattern.

### P13 — the quoted-literal matcher regresses the URL fixture; "still one rule" cannot hold — **resolved**

By deletion, which was the reviewer's preferred option and the one the fold took. The `rules-check.sh` extension is gone from every site round 2 listed: the Design bullet is replaced by "What holds the single spelling … is review and the phase-4 grep, not a rule"; the phase-1 fixture item is gone; the phase-2 `rules-check.sh` item is gone; the phase-3 `docs/engineering-rules.md` item is replaced by the `DEFERRED.md` measurement item. The only `rules-check.sh` mention left in the checklist is phase-4's "`scripts/rules-check.sh` over the edited docs", which runs the existing rule and does not extend it. The `Does not implement` line now names the URL fixture explicitly (`"https://example.com/giwri.toml"` must keep failing while `"registry.giwri"` must pass), so the evidence P13 supplied is carried forward rather than lost.

### P14 — three template spellings, an item converting two, a rule that sees none — **resolved**

Both halves are addressed. The count: `Consumes` now says "three spellings inside the `giwri.toml` template's raw string", the Design bullet says "names the directories three times inside one raw string", and phase 2 says "the `init_command.rs` template's three comment-line spellings". The rule's blindness: recorded in `Does not implement` as "the `giwri init` template spells the names inside one raw string a line-oriented rule cannot see". I confirmed the three sites on the tree — `init_command.rs:67` (`.giwri/`), `:68` (`.git/`), `:95` (`.giwri/`) — all inside the `r#"…"#` opened at `:46`.

One of the four places the count appears was not updated (P25), and the fold added a new claim about the template's tests that is false (P24). Both are new findings against new text, not a failure of P14's fix.

### P15 — the agreement test cannot call the predicates it compares — **resolved**

Both of the two options round 2 offered were applied: the predicates become `pub(crate)`, *and* the test moves to `capture_refinement.rs`'s test module. Either alone closes the finding, so it is closed. Applying both leaves the `pub(crate)` widening with no consumer (P28), and the fold files `capture_refinement.rs` under the wrong crate while doing it (P23).

On the question the brief raises — whether a test in grammar can call a function in ritual — the premise does not arise, because the prerequisite plan's D4 puts `capture_refinement` in **`giwri-ritual`**, the same crate as `capture_disposition`, not in `giwri-grammar`:

> | `giwri-ritual` | `capture_refinement`, `document_identity`, `document_normalization`, `elaborated_graph`, `graph`, `graph_error`, `graph_structural`, `record_members`, `runtime_identity`, `static_plan` |

So the agreement test is placeable exactly where the Design puts it: `capture_refinement.rs`'s own `#[cfg(test)] mod tests` (`capture_refinement.rs:259`), in `giwri-ritual`, naming both the predicates (same file) and `disposition` (same crate). It is the plan's *phase-1 heading* that says otherwise (P23), and the plan's *other* cross-crate assumption that fails (P22).

### P16 — `exclude: by` does not type-check — **resolved**

Verified byte-identically, as the brief asks. `crates/giwri-definition/src/project.rs:187-190`:

```rust
    IncludeEntirelyExcluded {
        include: CapturePattern,
        exclude: CapturePattern,
    },
```

`exclude` is a `CapturePattern`. `swallowing_exclude` (`:163-176`) returns `Option<&'a CapturePattern>` — `exclude.iter().find(|entry| matches!(capture_containment(entry, include), Some(Containment::Equal | Containment::Contains)))` — and the caller at `:128-136` writes `exclude: exclude.clone()`. `Iterator::find` over `exclude.iter()` yields `&self.exclude[i]` for the first matching `i`, so `capture.exclude[i].clone()` with `i` the relation's `Authored(i)` is the same `CapturePattern` value and the rendered message (`CaptureWarningKind::Display`, `:192-210`) is byte-identical. The nested pattern `if let NodeDisposition::Excluded { by: ExcludeIndex::Authored(i) }` is now written into both the Design bullet and the phase-2 item, so no unreachable arm is introduced.

### P17 — two unnamed public-surface edits — **resolved**

Both are named, and the fold picked a route rather than leaving it open, which is what P17 asked for. `Consumes` names "`ENGINE_STATE_DIRECTORY`, re-exported by `giwri-lore`'s `lib.rs` and used at two `giwri-cli` sites"; phase 2 says "delete `lore_store.rs`'s constant and make `giwri-lore`'s re-export point at the domain constant"; phase 1 adds "`giwri_lore::ENGINE_STATE_DIRECTORY` is the same item". The domain crate doc is named in the Design bullet ("its crate doc gains the reserved names to its list of nouns") and in the phase-2 item ("the crate doc names them").

I confirmed the sites: `crates/giwri-lore/src/lore_store.rs:72` is the definition, `crates/giwri-lore/src/lib.rs:54` the re-export, `crates/giwri-cli/src/ritual_command.rs:1505` and `crates/giwri-cli/src/error_code.rs:935` the two consumers. What the route the fold chose leaves behind is P29.

### P18 — the phase-4 grep can never pass as written — **resolved**

The quote is restored and the prefix alternative added: `grep -rn '"\.giwri"\|"\.giwri/\|"\.git"' crates/*/src`. Checked character by character against the two sibling literals P18 named:

- `".giwri-publish."` (`crates/giwri-engine/src/publish_mutation.rs:86`): `"\.giwri"` needs `"` `.` `g` `i` `w` `r` `i` `"` — the source's eighth character is `-`, no match. `"\.giwri/` needs `/` in the same position — no match. `"\.git"` needs `"` `.` `g` `i` `t` — the source's fifth character is `w`, no match.
- `".giwri-reclamation.lock"` (`crates/giwri-engine/src/runtime_cache_reclamation.rs:951`): same three failures at the same positions.

I ran the grep on the tree. It returns 62 lines; the five production spellings the slice converts are all present (`scope.rs:32`, `authority.rs:95`, `publish.rs:2240`, `lore_store.rs:72`, `git_provenance.rs:554`) and every other hit is inside a `#[cfg(test)]` region — I checked the eight that looked production-shaped by line number (`local_objects.rs:432`, `durable_registry.rs:639`, `recovery.rs:910`, `publish_command.rs:922`, `hermetic_store_resolution.rs:1578`, `hermetic_blob_cache.rs:1024`, `hermetic_provider.rs:1132`, `authority.rs:193`) and each sits after its file's `#[cfg(test)]`. So the item's stated outcome is reachable once phase 2 lands. Two residual gaps in the pattern are P31 and P32.

### P19 — "eleven" false positives is eight — **resolved**

The Design bullet now reads "eight of them false positives of three shapes". The arithmetic reconciles: 8 false positives + 9 genuine spellings (`scope.rs:32` counting twice, `authority.rs:95`, `publish.rs:2240`, `lore_store.rs:72`, `git_provenance.rs:554`, three template lines) = 17. One of the three shapes is named by only one of its two spellings (P30).

### P20 — "repoint `reserved_name_policy.rs`" is a no-op — **resolved**

Gone from the phase-2 item, which now reads "replace `publish.rs`'s `ENGINE_ROOT` and `git_provenance.rs`'s probe string with imports; delete `lore_store.rs`'s constant …". The Design bullet states the reason the importer is untouched: "the crate's `lib.rs` keeps `ENGINE_RESERVED_CAPTURE_SEGMENTS` at its current public path, so `reserved_name_policy.rs`'s import compiles unchanged". That sentence is now inaccurate for a different reason (P34).

### P21 — the parent's fold note names the wrong decision — **resolved**

`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`'s `## Review history` now reads "Slice 1's round 1 (same day) found that **decision 2** still placed the engine-reserved names' single home in `giwri-definition` … and decision 2 now says so"; both occurrences are corrected. This plan's own `## Review history` no longer attributes a decision number at all ("P1 and Q1 — the owner placed the reserved names' home in `giwri-domain`"), so the repeat is gone too. The parent's slices table (`:157`) and this plan's `Scope`/`Consumes` were already right.

---

## New findings

### P22 — `useless_narrowing` is in `giwri-grammar` and the relation is in `giwri-ritual`; grammar may not name ritual — **blocking**

The Scope names three call sites the slice unifies, the third being `Capture::useless_narrowing`, and the Design bullet spells the call: "It reads each include entry's disposition with `if let NodeDisposition::Excluded { by: ExcludeIndex::Authored(i) } = …`". Under the prerequisite the fold has just adopted, that call cannot be written.

- `useless_narrowing` is a method on `Capture` in `crates/giwri-definition/src/project.rs:114-139`, and the crate plan's D4 sends `project` to **`giwri-grammar`**.
- The relation is placed in **`giwri-ritual`**: the Scope says `crates/giwri-ritual/src/capture_disposition.rs`, and the phase-1 and phase-2 items repeat it.
- The crate plan's D7 is a *law with a checker*, not a convention: "`giwri-domain` and `giwri-threshold` may name none; `giwri-grammar` may name `giwri-domain`; `giwri-ritual` may name `giwri-grammar` and `giwri-domain`", enforced by the generalized `scripts/crate-dependency-check.py` its phase 6 creates. D1's table says the same in prose (`giwri-grammar` "depends on: `giwri-domain`").

So `project.rs` cannot `use giwri_ritual::capture_disposition::disposition`, and no import direction rescues it: ritual depends on grammar, and the dependency is one-way by construction.

The other three cross-crate directions this slice assumes do hold, which is what makes this one stand out:

| assumed direction | crates (D4) | permitted? |
| --- | --- | --- |
| relation reads `Capture`, `CapturePattern` | ritual → grammar (`project.rs`, `scope.rs:206`) | yes |
| relation and `validate_refinement` read `covers` | ritual → grammar (`path_overlap.rs`) | yes |
| `capture_walk.rs` calls the relation | engine → ritual | yes |
| `useless_narrowing` calls the relation | **grammar → ritual** | **no** |

**Recommendation: fix**, by homing the relation in `giwri-grammar` rather than `giwri-ritual`. Three options:

1. **`capture_disposition` lands in `giwri-grammar`.** Every direction then resolves: `project.rs` calls it in-crate; `capture_refinement.rs` (ritual) calls it downward; `capture_walk.rs` (engine) calls it downward; `covers` can stay `pub(crate)` in `path_overlap.rs` beside it (which also closes P33). The `NodeDisposition` rename survives and is strengthened — `Disposition` (`ritual.rs:922`) is a grammar type under D4, so the two would be *same-crate* neighbours and the collision is worse, not better, without the rename. The cost is that the crate plan's D1 charters ritual with "its Capture boundary" and D4 sends `capture_refinement` there, so this slice would be stating that the *relation over the authored table* is grammar while *refinement of a Ritual's selection against it* is ritual — a distinction D2's own test supports ("would exist if no file were ever authored": the relation is a pure function of `giwri.toml`, which is grammar's file, while refinement reads a Ritual). Stating it here, and saying so in the phase-0 layering record, is the work this option adds.
2. **Move `useless_narrowing` to `giwri-ritual`** with the relation. The plan explicitly refuses this ("`useless_narrowing` stays on `Capture` — moving it to `ProjectConfig` is motivated by the bindings, which slice 2 introduces"), and moving a `Capture` method out of the type's own crate to reach a helper inverts the reason the method exists.
3. **Drop the third call site from this slice**: keep `swallowing_exclude`, unify only the walk and the predicates, and let slice 2 fold `useless_narrowing` in when it moves the warning surface anyway. This shrinks the slice's claim from "three places" to two and leaves the duplication the `DEFERRED.md` entry names partly open.

Option 1 is the one I would take: it is the only one that keeps the slice's stated claim intact, it makes three of this round's other findings (P23's confusion, P27's placement, P33's hedge) fall out, and it answers the placement question with D2's own rule rather than against it. Whichever is chosen, the phase-0 layering record in `docs/boundary-summon-semantics.md` should name the crate, since that item is what discharges the deferred entry's prerequisite.

### P23 — the plan puts `capture_refinement.rs` in `giwri-grammar`; D4 puts it in `giwri-ritual` — **major**

The phase-1 checklist heading reads:

> `giwri-grammar` (`capture_refinement.rs`, `project.rs`):

The crate plan's D4 table sends `capture_refinement` to `giwri-ritual` (quoted under P15 above). The plan contradicts itself in the same fold: the Design's `Participation` bullet has `giwri-ritual`'s `lib.rs` gain the new exports "beside `capture_refinement`'s", which only makes sense if `capture_refinement` is in ritual — which it is.

The consequence is not cosmetic. The heading is what a reader uses to decide whether the agreement test can see the predicates and the relation at once; under the heading as written the test is in grammar, the relation is in ritual, and the test is unwritable — which is the shape the brief for this round suspected. Under D4 it is writable, and nothing needs changing except the heading. Leaving the heading wrong means the executor either believes an impossible thing or re-derives the table, and the one genuinely impossible call (P22) is the one the heading does *not* draw attention to, because `project.rs` really is in grammar.

**Recommendation: fix** — split the heading into `giwri-ritual` (`capture_refinement.rs`) and `giwri-grammar` (`project.rs`), which also puts the `useless_narrowing` item on the right side of whatever P22 decides.

### P24 — the template has no test that pins its bytes, so the guard guards nothing — **major**

Design: "the `giwri.toml` template in `init_command.rs` … is formatted from the constants exactly as it already formats the manifest name, **with the template's existing tests pinning that the written bytes do not change**." Phase 1: "*(guard)* the `init_command.rs` template tests: the written `giwri.toml` bytes are unchanged once the two comment lines are formatted from the constants."

No such test exists. `crates/giwri-cli/src/init_command.rs` has two tests that touch the template:

- `every_commented_stanza_uncomments_into_a_valid_configuration` (`:287-315`) extracts the commented *stanzas*, uncomments them, and calls `ProjectConfig::parse`. Its own doc says what it is: "This is the whole guard on the template, which is prose by design and cannot be assembled from the grammar constants without becoming unreadable".
- `init_writes_the_starter_and_reports_it` (`:319-326`) reads the written file and calls `ProjectConfig::parse`.

Both go through a TOML parser, which discards `#` comment lines. All three spellings this slice converts are in `#` comment prose (`:67`, `:68`, `:95`), two of them (`:67-68`) outside any stanza and therefore never even extracted. A conversion that rendered `.giwri//` , `giwri` , or the wrong constant would pass both tests unchanged.

Round 2's P14 said the conversion "is mechanically safe … so the template test at `init_command.rs:281-300` … is unaffected" — *unaffected* is true, *pinning* is not, and the fold upgraded one into the other. The `*(guard)*` label compounds it: the preamble defines a guard as an item that "passes on the tree this slice starts from", and this item describes a state that only exists after phase 2, so it is neither a guard nor a red test.

There is a second reason to take the file's own doc seriously: it is an argued position that this template should *not* be assembled from constants, written by whoever last touched it. The slice is proposing to do the thing that comment says not to do, and should answer it rather than pass it.

**Recommendation: fix**, in two parts. Drop the false claim from the Design bullet. Replace the phase-1 item with a real red test — assert that the rendered template contains the two expected comment lines built from `ENGINE_STATE_DIRECTORY` and `GIT_DIRECTORY` (`format!("# root participates. GIWRI's own engine state under {ENGINE_STATE_DIRECTORY}/ is always")` and the `:95` line), which fails before the conversion and passes after, and is the only thing that would catch a botched substitution. If the answer to the file's doc comment is "the comment is about the stanzas, not the prose", say so in the Design bullet, because the executor will read that comment.

### P25 — phase 1 still says "two comment lines" where everything else says three — **minor**

P14's correction reached `Consumes` ("three spellings"), the Design bullet ("three times inside one raw string") and phase 2 ("three comment-line spellings"), but the phase-1 item the same fold introduced says "once the **two** comment lines are formatted from the constants". `:67` and `:68` are the contiguous pair; `:95` is the third and is the one the two-line reading drops — the same omission P14 found in the previous shape.

**Recommendation: fix** — "three", or name the lines. Trivial, but it is the item that would be executed.

### P26 — the template does not format the manifest name, so the analogy is not on the tree — **minor**

Design: the template "is formatted from the constants exactly as it already formats the manifest name". It does not. `starter_configuration` (`init_command.rs:37-101`) interpolates exactly three values — `{SCHEMA_VERSION}`, `{id}`, `{name}` — and the string `giwri.toml` appears nowhere inside the raw literal. `PROJECT_MANIFEST` is imported at `:17` and used once, at `:173`, to build a path (`project_root.join(PROJECT_MANIFEST)`), outside the template entirely.

So the precedent the sentence leans on to make the conversion sound routine is a path join in a different function, not a template interpolation. The nearest true statement is that the template already interpolates a *constant* (`SCHEMA_VERSION`), which is enough to establish the mechanism without claiming a precedent that is not there. This matters a little more than usual because P24 shows the conversion has no test behind it, and the analogy is doing the reassuring.

**Recommendation: fix** — "exactly as it already interpolates `SCHEMA_VERSION`".

### P27 — the walk's golden table is filed under `giwri-ritual` but only `giwri-engine` can construct its inputs — **minor**

Phase 1 puts this under the `giwri-ritual` (`capture_disposition.rs`, new) heading:

> golden table for the walk: for every grant × selection × node case in the shared list, today's `Participation` answer is recorded as a literal expected value in the test file, and the new `NodeDisposition` reproduces it …

A *grant × selection* answer is `RefinedBoundary::conjoin`'s, and `RefinedBoundary`, `CaptureBoundary` and `Participation` are all in `crates/giwri-engine/src/capture_walk.rs`. `giwri-ritual` cannot name them: engine depends on ritual. Recording the expected values as literals (round 1's P5 fix) makes the *expectations* portable, but the left-hand side of the comparison — the boundary composed over a grant and a selection — still has to be built, and only engine can build it.

The plan already has a `giwri-engine` (`capture_walk.rs`) heading two items further down, which is where this belongs; the grant-only, node-level rows can stay in ritual beside the relation.

**Recommendation: fix** — move the golden-table item under the `giwri-engine` heading, keeping the shared case list as the thing both crates read.

### P28 — `pub(crate)` on the predicates has no consumer once the test is their own child module — **minor**

Design: "Both predicates become `pub(crate)` **so the agreement test can name them**; the test lives in `capture_refinement.rs`'s test module." The stated reason is false. `capture_refinement.rs` has `#[cfg(test)] mod tests` at `:258-259`, a child of the module that defines `grant_reaches` (`:166`) and `grant_authorizes` (`:193`); a child module can name its parent's private items without any visibility change. Round 2's P15 offered the two fixes as alternatives ("either … or …"); the fold applied both, and the first is now a visibility widening with no caller outside the file.

It is small, but this repository's stated preference is one canonical spelling and no surface that nothing consumes, and a `pub(crate)` on a predicate whose doc comments carefully explain why it is *not* the general-purpose relation invites exactly the reuse those comments argue against.

**Recommendation: fix** — keep the predicates private and drop the `pub(crate)` clause, or, if the executor is meant to have latitude, say that the test lives beside them and no visibility change is needed.

### P29 — the `giwri-lore` re-export survives with no production consumer, and it is off lore's charter — **minor**

Phase 2: "delete `lore_store.rs`'s constant and make `giwri-lore`'s re-export point at the domain constant, so the two CLI sites compile unchanged". I checked every consumer of the name:

| site | region |
| --- | --- |
| `crates/giwri-lore/src/lore_store.rs:1113`, `:1128`, `:2149` | after `#[cfg(test)]` at `:1101` — tests |
| `crates/giwri-cli/src/ritual_command.rs:1505` | after `#[cfg(test)]` at `:945` — test |
| `crates/giwri-cli/src/error_code.rs:935` | after `#[cfg(test)]` at `:261` — test |

There is no production consumer of `giwri_lore::ENGINE_STATE_DIRECTORY` anywhere in the workspace. The re-export at `crates/giwri-lore/src/lib.rs:54` exists to serve two test lines in another crate.

Two things follow. First, "so the two CLI sites compile unchanged" is buying nothing that two `use giwri_domain::ENGINE_STATE_DIRECTORY;` lines in test modules would not buy more cheaply. Second, it is off charter: `giwri-lore`'s crate doc (`lib.rs:1-12`) declares it "The Ritual-facing view of workflow-definition history … A facade, not a store", and `.giwri` is a fact about the engine's private root that has nothing to do with definition history. Keeping the re-export leaves a second public path to a name whose whole point in this slice is to have one, and it is the path a future reader is likeliest to import by accident, because it is the one that is already there.

**Recommendation: fix** — delete the re-export with the constant, and repoint the five test sites at `giwri_domain::ENGINE_STATE_DIRECTORY`. If the re-export is kept deliberately, the Design should say why a definition-history facade re-exports an engine-root name, because that is the sentence the next reader will need.

### P30 — the recorded measurement names one of the two sibling spellings, and attributes a conclusion to the wrong place — **minor**

Design: "eight of them false positives of three shapes (`self.git`, `registry.giwri`, `.giwri-publish.`)". The third shape has two spellings on the tree — `".giwri-publish."` (`publish_mutation.rs:86`) and `".giwri-reclamation.lock"` (`runtime_cache_reclamation.rs:951`) — and they are what make the count eight (2 + 4 + 2). Naming only one leaves the later rule's author to rediscover the other, which is the one thing the `DEFERRED.md` entry exists to prevent.

Separately, the phase-3 item says the entry carries "the measurement **from Design** … and the conclusion that the two name classes need two match modes". Design states the measurement but not that conclusion; the conclusion is in the `Does not implement` line. An executor writing the entry from the Design section alone would leave out the part that tells the future rule's author what shape the rule has to be.

**Recommendation: fix** — name both sibling spellings in the Design bullet, and have the phase-3 item cite the `Does not implement` clause as well, or move the two-match-modes conclusion into the Design bullet so one place holds the whole measurement.

### P31 — the phase-4 grep drops the `".git/` alternative — **minor**

Round 2's P18 recommended `'"\.giwri"\|"\.giwri/\|"\.git"\|"\.git/'`; the fold took three of the four. `".git/…"` is idiomatic in this tree — `crates/giwri-definition/src/project.rs:976`, `crates/giwri-engine/src/capture_walk.rs:855`, `:1287`, `crates/giwri-engine/src/publish.rs:8307`, `crates/giwri-engine/src/git_provenance.rs:1012` all spell it, and `crates/giwri-definition/src/scope.rs:407` spells `".git/objects/"` — so a production one is a plausible future spelling. Today all of those are in test regions, so the item passes; the gap is in what it would catch tomorrow, and the item's stated purpose is to stand in for a rule that does not exist.

**Recommendation: fix** — restore the fourth alternative. Symmetry with the `.giwri` half is the argument; there is no cost.

### P32 — the grep cannot see the template, which is the largest spelling site — **minor**

Design: "What holds the single spelling in this slice is review and the phase-4 grep, not a rule." The grep is `grep -rn '"\.giwri"\|"\.giwri/\|"\.git"' crates/*/src`, and every alternative begins with a `"`. The three template spellings (`init_command.rs:67`, `:68`, `:95`) are TOML comment prose inside a raw string and contain no quote character, so the grep matches none of them — I confirmed this by running it: `init_command.rs` does not appear in the 62 lines of output.

This is the same blind spot the `Does not implement` line records as one of the reasons the *rule* is out of scope. The plan says so about the rule and not about the substitute it names in its place, so the reader is left believing the phase-4 item covers three sites it cannot see — and those three are exactly the ones P24 shows have no test behind them either.

**Recommendation: fix** — one clause on the Design bullet or the phase-4 item saying the grep sees quoted literals only and that the template's three prose spellings are held by review and by the phase-1 template test (whatever P24 makes of it).

### P33 — `covers`'s visibility is stated and then unstated — **minor**

Design: "Because the relation lives in `giwri-ritual` and `path_overlap.rs` in `giwri-grammar` after the crate plan, `covers` is exported `pub` from grammar rather than `pub(crate)`; **the executor confirms which after re-deriving the tree**."

The plan-layout rule asks for design as settled conclusions. This one is settleable now from the documents the plan already cites: D4 places `path_overlap` in grammar and `capture_refinement` in ritual, D7 permits ritual → grammar, so if the relation stays in ritual the answer is `pub`, and if P22 moves it to grammar the answer is `pub(crate)`. Either way it follows from the home, not from a re-derivation. The sentence as written leaves a public-surface decision to whoever runs the plan.

**Recommendation: fix** — state the visibility as a consequence of P22's decision, in one clause, and delete the hedge.

### P34 — "`reserved_name_policy.rs`'s import compiles unchanged" is not true under the prerequisite — **minor**

Design: "the crate's `lib.rs` keeps `ENGINE_RESERVED_CAPTURE_SEGMENTS` at its current public path, so `reserved_name_policy.rs`'s import compiles unchanged." The import is `crates/giwri-engine/src/reserved_name_policy.rs:11`: `use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;`. The prerequisite dissolves `giwri-definition` — D6: "`giwri-definition` is renamed to `giwri-grammar`", and its phase 5 rewrites every `giwri_definition::` import — so the line changes regardless of what this slice does.

The `Consumes` line's caveat ("File paths above are those of the `0.4.0` tree; the executor re-derives them against the tree the crate plan leaves") covers *paths*, which is why I am not raising the other `0.4.0` citations. It does not cover a claim that a line of code is untouched, and that claim is the whole point P20's fix was making.

**Recommendation: fix** — "so `reserved_name_policy.rs` keeps importing the array from the crate's root rather than from the vocabulary module", which is the invariant that actually survives the rename.

---

## Questions

None. Everything in this round is decidable by reading `1866f7e` and the two plan documents; the one thing I could not settle by reading — whether the crate plan's D4/D7 will survive its own review — is a sequencing risk, recorded in the assessment rather than as a question, because the slice's blocker (P22) holds under any layering law that keeps grammar below ritual.

---

## What was verified and held

All on `19a3754` / `1866f7e`, plus `origin/plans/crate-responsibilities`:

- **`IncludeEntirelyExcluded.exclude` is a `CapturePattern` and `capture.exclude[i].clone()` reproduces today's value.** `project.rs:187-190`, `:163-176`, `:128-136`; `find` returns the first match in authored order, which is `Authored(i)` by construction. The byte-identical-message claim is sound.
- **`LogicalPath::from_canonical_static` takes `&'static str`** (`crates/giwri-domain/src/path.rs:81`, `pub(crate)`), and `reserved.rs` would be in the same crate, so `EnginePrivateRoot::giwri_state`'s rewrite type-checks.
- **The phase-4 grep passes on a tree where the sibling names remain**, verified character by character and by running it (P18). All 62 hits are the five production spellings plus test regions.
- **`ENGINE_RESERVED_CAPTURE_SEGMENTS` is `[&str; 2]` at `scope.rs:32`** and `CapturePatternError::EngineReserved` holds `&'static str` (`scope.rs:403-424`), so the constant can move to domain and be re-exported without touching the refusal's type.
- **The three template spellings are where the plan says**, inside one `r#"…"#` opened at `init_command.rs:46`, and the interpolation mechanism (`format!` with inline captures, no other braces in the body) is capable of the conversion.
- **`capture_refinement.rs` has its own `#[cfg(test)] mod tests`** (`:259`), which is what makes the agreement test placeable without any visibility change (P28).
- **The predicates and pre-checks are unchanged** from round 2's reading: `grant_reaches` `:166-173`, `grant_authorizes` `:193-199`, `covers` `:141-146`, `reachable_from` `:149-151`, the two pre-checks at `:214-220` and `:233-239` ahead of their predicates.
- **The `DEFERRED.md` entry is still the one the slice closes** (`DEFERRED.md`, "One shared relation for the capture boundary algebra (2026-09-04)"): its first named option is "lift a pure relation into `giwri-definition` and have the walk compose it with its descent policy", its prerequisite is "a decision about where capture boundary authority is *stated* … recorded in `docs/boundary-summon-semantics.md` before either implementation moves" — which phase 0's first item discharges — and its **Until then** clause is the sentence phase 2 strikes (`capture_refinement.rs:49-53`). The entry's own layering note ("`giwri-engine` — the crate `giwri-definition` may not depend on") is the same law P22 applies one crate lower.
- **Layout (step 10).** `## Review history` is the last H2; nothing above it carries a finding id, round number, probe label, or record path; the three lexicon hits are the metadata date convention, a live `Consumes` dependency, and an executor instruction. Checklist: **31** unticked items across four phases, down from 32, within the process's ~30-item slice guidance. No checklist item names a finding; the one item that touches another plan's state ("parent plan 'Slices' table: mark this slice landed with the commit") is an action this plan performs, not a lookup, and has stood unchallenged for two rounds.
- **Guards.** Four of the five `*(guard)*` items are correctly labelled and pass today: the two widening specimens, the existing `capture_refinement.rs` assertions, the two `inert_exclude` warnings, and the existing `capture_walk.rs`/`capture.rs` tests with their tree digests. The fifth is P24.
- **Coverage of every new arm.** `NodeDisposition`'s four variants are each produced by a named phase-1 row (rules 2–7), `ExcludeIndex`'s two by rule 2 and rule 4, `conjoin`'s composition by the exhaustive 4 × 4 item, and the walk's `Unmapped`-as-`Excluded` descent by the unchanged existing walk tests; no `Display` is added, which keeps the hand-written-impl coverage rule out of play.
- **`NodeDisposition` is the right name under either home.** `giwri_definition::Disposition` (`ritual.rs:922`) goes to `giwri-grammar` under D4 and is imported by five `use` lines in `giwri-engine` and thirteen qualified paths in `giwri-cli`; the collision the crate plan's D9 measures is real and the rename answers it whichever crate the relation lands in.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 3 → 1 → 1. Flat, not falling, and the blocker moved decision: round 1's and round 2's were on the `rules-check.sh` rule (now deleted); this one is on the crate prerequisite the same fold adopted. |
| **New findings per round, all severities** | 12 → 9 → **13**. Rising. The reserved-grammar half produced 5 (P24, P25, P26, P29, P30) against round 2's 9, so the decision round 2 questioned is quieting; the new surface — the crate prerequisite — produced 4 in its first round (P22, P23, P27, P33) plus one it invalidated (P34). |
| **Second-order share** | **12 of 13** cite text the round-2 fold introduced or rewrote; only P26 (the manifest-name analogy) was carried across unchanged. Every one of the twelve is genuinely fold-caused rather than second-order by construction: the fold's deletion of the rule was clean, but its *other* change — adopting an unlanded plan's crate table — was not checked against that table's contents. Far above the "roughly half" threshold, for the second round running. |
| **Checklist item count** | 28 → 32 → 31. Stabilized, which is the one clearly good signal. The fold removed four rule items and added three. |
| **Premise failures** | None. Every round-2 premise I re-checked held, including the two the brief asked me to doubt (the `CapturePattern` type of `IncludeEntirelyExcluded.exclude`, and the grep against the sibling names). Round 2's own "eight, not eleven" correction is confirmed. |
| **Findings per decision** | The boundary-relation decision: 0 in round 2, 1 in round 3 (P22, and only because of where the relation is placed). The `rules-check.sh` decision: 11 across rounds 1–2, **0** now — deleting it worked. The new decision, *"take `agent-plans/2026-09-17-crate-responsibilities.md` as a hard prerequisite and pre-adopt its placements"*: **4 in its first round**, including the only blocker. Past the threshold of three on its first appearance. |
| **Unmeasured premises** | One, and it is not measurable by this line: whether D4, D7 and the `giwri-ritual`/`giwri-grammar` names survive the crate plan's own review. That plan is at round 1 with 12 findings folded and no converged round. Every module path, crate name, and visibility decision in this slice now depends on it. |

**Recommendation: question the decision.**

The decision to question is the one the fold took between rounds and that no round has yet reviewed: **that this slice should name an unconverged plan as a hard prerequisite and write its checklist in that plan's vocabulary.** It has produced four findings in its first exposure, including the round's only blocker, and it is the reason the new-finding count went *up* in a round that closed twenty-one prior findings.

The evidence for questioning it is not that the crate split is wrong — D2's placement rule is the first thing in this repository that answers "where does a type live" by rule, and this slice is the plan that made the need visible. It is that the coupling is asymmetric and expensive:

- The slice gains nothing behavioural from the prerequisite. Every item is behaviour-preserving, and the relation, the constants, and the imports all land identically in `giwri-definition` today.
- It pays for it in precision. Three of this round's findings (P23, P27, P33) are the plan mis-stating or declining to state where something lands, and one (P34) is a claim the rename invalidates. `Consumes` now carries two "the executor re-derives it" escapes, which is the plan handing its own placement decisions to whoever runs it.
- It pays for it in schedule. The crate plan is a 205-file-class rename touching 122 `use` blocks in five crates; slice 1 is a ~31-item behaviour-preserving change that was cut out of a 93-item parent precisely because "a 93-item plan went stale twice in two days while it waited". Slice 1 now cannot start until the wider change lands, which is the staleness risk the split was made to avoid, pointed the other way.

Two forms, for the maintainer:

1. **Decouple.** Write the slice against the tree as it stands (`giwri-definition`, `grammar/reserved.rs`), keep D9's `NodeDisposition` name (which costs nothing and is right either way), and let whichever plan lands second re-point the module paths — a mechanical rewrite the crate plan's phase 5 is already doing for 122 import blocks, where two more modules are noise. This closes P23, P27, P33 and P34 outright and reduces P22 to a question about `giwri-definition`-internal module placement, where no dependency law bites. The cost is that `capture_disposition.rs` is written once in a crate that is about to be split, and the crate plan's D4 table gains a row.
2. **Keep the prerequisite and settle P22 first.** Decide the relation's home — my recommendation is `giwri-grammar`, per P22 option 1 — record it in the phase-0 layering item, and correct P23, P27, P33, P34 with it. This keeps the slice's three-call-site claim whole, but it means slice 1's review line now waits on the crate plan's, and any D4 change in that plan's next round reopens findings here.

Either way the remaining eleven findings are one editing pass, and the reserved-grammar half is finally quiet — the one decision that carried eleven findings over two rounds produced none in this one, which is the deletion working exactly as round 2 predicted. If the maintainer takes option 1, the next round has a plan with no blocker and no dependency on an unconverged document, which is where "freeze and execute" becomes available.

One process note, recorded here rather than as a finding: §2 "Between rounds" requires enumerated options and a reasoned recommendation for *every* open finding. The fold's record does that for P13/P14 (three options, the choice, and the reason each alternative was rejected) and for the crate prerequisite it states the change but not the alternatives; P15–P21 are recorded as outcomes only. P15 is where that shows — both of the two offered options were applied instead of one being chosen, which is what P28 is. The second-order share of 12 of 13 is the signal the requirement exists to move.
