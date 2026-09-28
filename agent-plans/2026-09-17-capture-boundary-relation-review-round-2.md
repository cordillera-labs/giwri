# Plan review round 2 — `agent-plans/2026-09-17-capture-boundary-relation.md`

**Plan:** `agent-plans/2026-09-17-capture-boundary-relation.md` ("one Capture boundary relation, one reserved grammar")
**Snapshot:** `60b2f88` ("docs(plan): fold slice 1 round 1 — the reserved names live in giwri-domain"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. `60b2f88` is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`.
**Round:** 2. Prior round: `agent-plans/2026-09-17-capture-boundary-relation-review-round-1.md` on `eff677d` (12 findings, 2 questions). The fold is `60b2f88`, which also corrected the parent plan.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "Plan layout", "Between rounds", "Convergence assessment")
**Verdict:** `findings` — 12 of 12 prior findings `resolved`, both questions answered, 9 new findings (1 blocking, 1 major, 7 minor).

The boundary-relation half of this slice is, on this reading, done. I re-derived the seven-rule list against `CaptureBoundary::participation` (`crates/giwri-engine/src/capture_walk.rs:269-291`) rule by rule and it reproduces today's answer for every shape; I re-checked the two qualified predicate equivalences against `capture_refinement.rs:166-173`, `:193-199` and the two pre-checks at `:214-220`, `:233-239` and could not construct an input inside the stated domain where they differ, nor one outside it that the pre-checks do not catch. P3–P8 and P10–P12 are closed on text I inspected rather than on the history's claim.

Every new finding lands on the other half — the reserved grammar and the `rules-check.sh` rule — and one of them is the same shape as round 1's P2: the replacement matcher, taken literally, breaks an existing fixture the plan promises it preserves. That decision has now drawn a blocking finding in each of two rounds, which is why the convergence recommendation below is not "another round".

---

## Prior findings

### P1 — the single-home claim was false and `authority.rs` could not import upward — **resolved**

The home moved to `giwri-domain` (Design line 36: "A new `crates/giwri-domain/src/reserved.rs` holds `ENGINE_STATE_DIRECTORY = \".giwri\"` … `EnginePrivateRoot::giwri_state` reads `ENGINE_STATE_DIRECTORY`"), which is the one placement P1's dependency table left open. I checked the mechanics the fold depends on rather than accepting them:

- `LogicalPath::from_canonical_static` takes `&'static str` (`crates/giwri-domain/src/path.rs:81`: `pub(crate) fn from_canonical_static(value: &'static str) -> Self`), so `Self(LogicalPath::from_canonical_static(ENGINE_STATE_DIRECTORY))` at `crates/giwri-domain/src/authority.rs:95` type-checks against a `const ENGINE_STATE_DIRECTORY: &str = ".giwri";` in the same crate.
- Every named migration target depends on `giwri-domain`: `crates/giwri-engine/Cargo.toml:2`, `crates/giwri-lore/Cargo.toml:2`, `crates/giwri-cli/Cargo.toml:3`, `crates/giwri-store/Cargo.toml:2`.
- Nothing in the repository forbids the module. `docs/engineering-rules.md:289-294` states the only constraint on `giwri-domain` — "no I/O at all … already enforced, by `scripts/portable-check.sh` compiling it for a foreign target" — which a `&str` constant cannot violate; `reserved` is not on the forbidden-module-name list (`scripts/rules-check.sh:21`, `:120`).
- `scope.rs:236`'s `for reserved in ENGINE_RESERVED_CAPTURE_SEGMENTS { … CapturePatternError::EngineReserved(reserved) }` keeps working through a re-export: the variant holds `&'static str` and the array's elements stay `'static`.

The parent's corresponding text was corrected in the same commit. See P21 for the one thing the parent's own fold note got wrong.

### P2 — the substring matcher cannot carry `.giwri`/`.git` — **resolved**

Design line 39 replaces the substring test with "a string literal whose content is the name or the name followed by `/`", and line 38 states the sibling names out of scope. I re-ran round 1's enumeration on `1866f7e` (production regions only, `grammar/` and `tests.rs`/`tests/` excluded, comment mask applied by hand) and checked each of the seventeen hits against the rule as specified:

- catches every production spelling the plan needs: `scope.rs:32` (`[".giwri", ".git"]`), `authority.rs:95`, `publish.rs:2240`, `lore_store.rs:72`, `git_provenance.rs:554` (`root.observe(OsStr::new(".git"))`);
- rejects all eight of the shapes round 1 called false positives: `self.git.as_ref()` / `&self.git` (`crates/giwri-engine/src/capture.rs:339`, `:361` — no quote at all), `"registry.giwri"` (`lore_store.rs:1062`, `durable_registry.rs:120`, `:136`, `durable_content_index.rs:25` — literal content is `registry.giwri`, not `.giwri`), `".giwri-publish."` (`publish_mutation.rs:86`) and `".giwri-reclamation.lock"` (`runtime_cache_reclamation.rs:951`);
- the prefix half (`the name followed by "/"`) is needed by no site on the tree — every `.giwri/store/…` spelling is inside a `//!` doc comment the mask removes (`crates/giwri-store/src/durable_registry.rs:7`, `local_objects.rs:7-8`) — but it is exercised by the plan's own `".giwri/state"` fixture, so it is harmless rather than dead;
- there is no `format!("{}.giwri/…")` or `concat!` spelling in any production region; the only multi-line spelling is the `init_command.rs` raw-string template, which P14 takes up.

The substring defect P2 named is therefore fixed. What the fold did *not* verify is what the new matcher does to the name it already carried; that is P13, a new finding rather than a reopen, because it is a different defect on the same decision.

### P3 — the predicate equivalence was false as stated — **resolved**

Design line 29 qualifies both equivalences "**for a node no grant exclude covers**" and names the two pre-checks that establish it. I checked the qualification for completeness rather than for plausibility, by walking the seven rules against each predicate:

| rule | `disposition` | `grant_reaches` (`:166-173`) | `grant_authorizes` (`:193-199`) |
| --- | --- | --- | --- |
| 2 (exclude covers) | `Excluded` | — outside the domain | — outside the domain |
| 3 (`include` absent) | `Included` | `is_none_or` → `true` ✓ | `is_none_or` → `true` ✓ |
| 4 (`include = []`) | `Excluded{EmptyGrant}` | `.any()` over empty → `false` ✓ | `false` ✓ |
| 5 (include covers node) | `Included` | `is_some()` → `true` ✓ | `covers` → `true` ✓ |
| 6 (node ancestor of include) | `Traverse` | `ContainedBy` is `Some` → `true` ✓ | `covers` is `Equal\|Contains` only → `false` ✓ |
| 7 (unrelated) | `Unmapped` | `None` → `false` ✓ | `false` ✓ |

Both equivalences hold across rules 3–7 with no further qualification, and rule 4 — the case the unqualified statement would also have got wrong, since `Some([])` makes `grant_reaches` false while the whole-root arm makes it true — falls out correctly. The remaining shape worth naming (`include` present, node outside every include, under no exclude) is rule 7 and agrees. The domain's complement is exactly what `validate_refinement` refuses first: `SourceExcluded` at `:214-220` before `grant_reaches` at `:221`, `IncludeExcluded` at `:233-239` before `grant_authorizes` at `:239`, both through the same `covers` at `:141-146`.

The split agreement test at line 56 is writable as specified — the second half is reachable through the public `validate_refinement` for every exclude-covered case, at minimum "as the source", where `SourceExcluded` fires unconditionally. One mechanical obstacle remains, which is P15.

### P4 — the `Excluded { by }` map was partial and its tie-break unstated — **resolved**

Rule 2 (line 20) now reads "where `by` is the **first** such exclude in authored order — the same `.find` choice `swallowing_exclude` makes today", which matches `crates/giwri-definition/src/project.rs:165-176` (`exclude.iter().find(...)`); the phase-1 item at line 60 adds the two-covering-exclude specimen (`include = ["src/lib.rs"]`, `exclude = ["src/", "src/lib.rs"]` → names `src/`) that pins it, and line 31 states the sentinel unreachable from `useless_narrowing` with the reason (an empty include set has no entries to iterate — confirmed at `project.rs:127`). Both gaps P4 named are closed. A third, which P4 did not name, is P16.

### P5 — the walk-parity test could not exist after phase 2 — **resolved**

Line 55 is now a golden table: "today's `Participation` answer is recorded as a literal expected value in the test file, and the new `Disposition` reproduces it under `Take ↔ Included`, `Traverse ↔ Traverse`, `Skip ↔ {Excluded, Unmapped}`; the table is written and checked against the current code before phase 2 and survives it as the contract". That is exactly the shape P5 recommended and it satisfies `CLAUDE.md`'s "preserve the existing behavioral contract with tests before replacing the old path".

### P6 — rule precedence stated two ways — **resolved**

Lines 18–26 are one ordered list with slice 2's insertion point marked as rule 1. I checked the two orderings P6 made load-bearing against `capture_walk.rs:269-291`:

- rule 2 before rule 3: today `if self.capture.exclude.iter().any(covers) { return Participation::Skip; }` (`:276-278`) precedes `let Some(include) = … else { return Participation::Take; }` (`:279-281`) — excludes first, unconditionally ✓;
- rule 4 before rule 5: for `include = Some([])` today's code falls past the `None` arm, both `.any()` scans are false, and it returns `Skip` (`:290`), which the plan's `Excluded { by: EmptyGrant }` reproduces under the mapping ✓; the ordering of 4 against 5–6 is vacuous for an empty set, so no behaviour rides on it.

Rules 5 and 6 likewise match `:282-289` (`covers` → `Take`; `== Some(Containment::ContainedBy)` → `Traverse`), and rule 7 matches `:290`.

### P7 — `Participation` is public API and neither `lib.rs` edit was named — **resolved**

Line 28 now names both: "the `pub use` of `Participation` in `crates/giwri-engine/src/lib.rs` is removed, and `crates/giwri-definition/src/lib.rs` gains `pub mod capture_disposition` and a `pub use` of `Disposition`, `ExcludeIndex`, `disposition` beside `capture_refinement`'s". `crates/giwri-engine/src/lib.rs:351` is the only mention of `Participation` outside `capture_walk.rs` in the whole workspace, so that edit is sufficient for this type. Two *other* unnamed public-surface edits the fold introduced are P17.

### P8 — `covers`/`reachable_from` were private and only one is used — **resolved**

Line 30 moves `covers` to `path_overlap.rs` as `pub(crate)` and drops `reachable_from` from the sentence, correctly: `reachable_from` (`capture_refinement.rs:149-151`) is `validate_refinement`'s own source check at `:228` and has no analogue in the relation. I confirmed `path_overlap.rs` has no existing equivalent (its exports are `containment`, `capture_containment`, `equal_scope_join`, `refines` — the last over `BindingKind`, unrelated), that `covers` is defined purely in terms of `capture_containment`, and that `capture_walk.rs:270-275`'s inline closure is `covers` and not the symmetric `capture_containment(...).is_some()` that `grant_reaches` uses — so deleting it is a genuine duplication win and not a semantic merge of two different predicates.

### P9 — the `DEFERRED.md` status vocabulary and the early strike — **resolved**

Phase 0 line 48 now says "leave the status `Pending`"; the strike moved to phase 2 (line 80), immediately after the item at line 78 that makes the clause false; phase 3 line 84 flips to `Completed`. `Pending` and `Completed` are both in the format comment's vocabulary at `DEFERRED.md:10` (`Pending | Completed | Cancelled`), and the three items are consistent in that order. The clause being struck is real: `capture_refinement.rs:49-53` is "The one canonical predicate over a Capture boundary lives with the walk that asks it", which line 78's item rewrites.

### P10 — phase 1 labelled "(red)" with green items, one that cannot fail — **resolved**

The heading is now "Tests first" with the line-46 preamble distinguishing guards from red items, four items carry *(guard)*, and the `CaptureRecord`-bytes half is gone from both the Scope line and the phase-1 item (line 66 keeps only the tree-digest pin). One residue: the golden-table item at line 55 is green when written and red only in its second half, so it fits neither side of the preamble's dichotomy. That is a wording nuance in an item whose content P5 fixed, not a defect worth a finding.

### P11 — residue above the `## Review history` cut — **resolved**

All five sites are gone. I re-ran the verifier's lexicon (`agent-plans/2026-08-29-plan-review-process-plan.md:603`) over everything above the cut: the `(Complete)` execution-status citation, the "a red test **there**" checklist pointer, the "the deferred entry names" lookup (lines 57 now names both specimens inline), the "decision 8" checklist opener, and the slice-3 production comment (line 81 now reads "with a comment saying it is because nothing reports the distinction yet"). The only lexicon hit above the cut is line 3's `**Date:** 2026-09-17 (revised the same day after round 1)`, which is the repository's established metadata convention — `agent-plans/2026-08-29-plan-review-process-plan.md:3` and six other plans carry the same shape, including the process plan that defines the lexicon. That is a known conflict between the lexicon and the metadata convention, not a defect in this plan.

### P12 — unreachable match arms under the coverage gate — **resolved**

Line 31 specifies the `if let Disposition::Excluded { by } = …` read with the reason ("the other arms are unreachable and are not written"), and the `Display` on `ExcludeIndex` is removed from the slice (line 17: "It carries no `Display` in this slice"), which is the right call under the measured rule that a hand-written impl is counted where an unused derive is elided. The `if let` as spelled is not quite sufficient; see P16.

### Q1 — should the reserved segments live in `giwri-domain`? — **answered**

Yes, by owner decision recorded in the fold (`## Review history`: "The owner chose the first: `giwri-domain` holds the path logic"). The layering argument is sound on the evidence in P1 above.

### Q2 — is `git_provenance.rs:554`'s `.git` the same fact as the reserved segment? — **answered**

No, and the fold takes the second of the two routes Q2 named: three constants for two strings, with `GIT_DIRECTORY` its own name (line 36). I checked the site rather than the argument. `git_provenance.rs`'s own prose is about Git's directory as Git's fact — `:551` "exactly as one without a `.git` has no provenance to offer", `:38` "A starting revision and a ref could be read straight out of `.git`" — so importing a constant named `GIT_DIRECTORY` says what the site means, where importing `ENGINE_RESERVED_CAPTURE_SEGMENTS[1]` would not. Homing `GIT_DIRECTORY` in a module named `reserved` is a mild stretch, but the plan states the reason in the same sentence ("a name Git fixes and GIWRI merely respects"), which is enough for a reader.

---

## New findings

### P13 — the quoted-literal matcher regresses the manifest-name rule's URL fixture, and "still one rule" cannot hold — **blocking**

Design line 39 respecifies `code_outside_comments_naming` as "a name list … a string literal whose content is the name or the name followed by `/`", says "Still one rule, one production-region mechanism, one exclusion list", and closes "The manifest-name fixtures keep passing unchanged." Phase-1 line 63 makes that a test: "every existing `giwri.toml` fixture keeps its verdict."

One existing fixture does not. `scripts/rules-check.test.sh:344-357`:

```sh
# The comment mask must not mistake the `//` of a URL scheme for a comment
# opener: a manifest name embedded in a string literal is code, and truncating
# the line at `https:` would hide exactly the re-spelling this rule exists to
# catch.
printf 'const DOCS: &str = "https://example.com/giwri.toml";\n' \
    > "${repo}/crates/demo/src/marker.rs"
git -C "${repo}" add .
if output="$(GIWRI_REPO_ROOT="${repo}" bash "${check_script}" 2>&1)"; then
    echo 'rules-check test failed: a manifest name inside a URL literal was accepted' >&2
    exit 1
fi
```

The fixture requires this line to **fail** the rule. That literal's content is `https://example.com/giwri.toml`, which is neither `giwri.toml` nor `giwri.toml/`, so under the specified matcher it passes and the fixture breaks. The substring test at `scripts/rules-check.sh:320-327` is not an accident for this name — the mask's own comment at `:284-293` says the mask exists precisely so that `"https://example.com/giwri.toml"` is not truncated at the scheme and lost.

The other four manifest fixtures survive: `:326` (`const MARKER: &str = "giwri.toml";`) still fails as required, `:339` and `:363` (doc prose and block comment) still pass, `:319` is inside `grammar/`-exempt shape. So it is one fixture — but it is the one the rule's own comment calls "exactly the re-spelling this rule exists to catch", and it exposes the structural point: `giwri.toml` must match as a substring of a literal and `.giwri` must not, so a single content filter over a single name list cannot serve both. "Still one rule … one exclusion list" is the sentence round 1's P2 already found unachievable in the previous shape, and it is unachievable in this one for a different reason.

**Recommendation: fix.** Give the name list a per-name match mode — the manifest name keeps `index(masked_line, name) > 0`, the two reserved segments get the quoted-literal test — and say so in both the Design bullet and the phase-2 item at line 74, replacing "Still one rule" with what is actually still shared (the file set, the production region, the mask, the exclusion list). Add the URL fixture to the phase-1 item at line 63 as a case that must keep failing, since it is the one the change would silently flip. `defer` is also defensible and is the option round 1's convergence assessment named: drop the `rules-check.sh` extension from this slice entirely and let the constants land without a guard, since the relation half consumes nothing from it — see the convergence assessment below.

### P14 — the `init_command.rs` template has three spellings, the phase-2 item converts two, and the rule sees none of them — **major**

The `Consumes` line (line 6) names `crates/giwri-cli/src/init_command.rs:67-68,95` — three lines. Phase-2 line 73 converts two: "format the `init_command.rs` template's **two comment lines** from the constants". Lines 67 and 68 are the contiguous pair; line 95 is the third:

```
67: # root participates. GIWRI's own engine state under .giwri/ is always
68: # excluded, unconditionally, and Git's .git/ administrative state is never
...
95: #                                under .giwri/ is created on first use)
```

Line 95 would be left spelling `.giwri/`, against the Scope line's "every production spelling in the workspace is an import".

The second half is worse for the claim. All three lines sit *inside one raw string literal* (`r#"…"#` opened at `init_command.rs:46`) whose `#` characters are TOML comment markers, not Rust ones. The Rust comment mask (`rules-check.sh:295-316`) does not touch them, but neither does the matcher: the scan is line-oriented (`production_region` emits `NR ":" $0`, every content filter reads one record per line), and none of lines 67, 68, 95 contains a quote character at all. So the rule as specified fires on none of the three, before and after the conversion. The Scope's "hold that with a `rules-check.sh` rule" does not hold for the template, and the fixture item at line 63 has no case in this shape, so nothing would notice a future template line re-spelling the name.

I confirmed the conversion itself is mechanically safe: `starter_configuration` is already a `format!` with inline captures (`{SCHEMA_VERSION}`, `{id}`, `{name}`), the template body contains no other braces, an in-scope `const` is capturable by name, and `{ENGINE_STATE_DIRECTORY}/` renders the same bytes — so the template test at `init_command.rs:281-300`, which parses the template's uncommented stanzas, is unaffected.

**Recommendation: fix.** Say "three lines" (or name them), and state in the Design bullet at line 38 that the template is prose inside one literal that the line-oriented rule cannot see, so the conversion there is hygiene rather than something the rule enforces — or add a fixture in the template's shape and accept that the matcher needs a multi-line notion, which is a materially larger change and argues for the `defer` option in P13.

### P15 — the agreement test cannot call the predicates it compares — **minor**

Phase-1 line 56 places the agreement test under the `giwri-definition` (`capture_disposition.rs`, new) heading and has it call `grant_reaches` and `grant_authorizes`. Both are private to their module: `capture_refinement.rs:166` is `fn grant_reaches(...)` and `:193` is `fn grant_authorizes(...)`, neither `pub` nor `pub(crate)`, and `crates/giwri-definition/src/lib.rs:56` exports only `RefinementError` and `validate_refinement`. A `#[cfg(test)] mod tests` in `capture_disposition.rs` is a sibling module and cannot name them, so the test as specified does not compile. Round 1's P8 fixed exactly this class for `covers` and the fold applied it there; the two predicates were missed.

**Recommendation: fix** — one clause on line 56 or on the Design bullet at line 29 saying either that the two predicates become `pub(crate)` for the agreement test, or that the agreement test lives in `capture_refinement.rs`'s own test module and only the golden table lives in `capture_disposition.rs`. The second is the smaller change and keeps the predicates private, which is what their doc comments assume.

### P16 — `ExcludeIndex` is an index and `IncludeEntirelyExcluded.exclude` is a pattern; `exclude: by` does not type-check — **minor**

Line 31 specifies the read as `if let Disposition::Excluded { by } = …` and the map as "`include_entirely_excluded { include, exclude: by }`". `by` is an `ExcludeIndex` — "either an authored position into `capture.exclude` or the `EmptyGrant` sentinel" (line 17) — while the warning field is a pattern: `crates/giwri-definition/src/project.rs:187-190`,

```rust
    IncludeEntirelyExcluded {
        include: CapturePattern,
        exclude: CapturePattern,
    },
```

so the executor must resolve the index back to `self.exclude[i].clone()`. That resolution is where P12's problem reappears: a `match by { Authored(i) => …, EmptyGrant => … }` re-introduces the arm line 31 declares unreachable, under a 100% line / 100% function coverage gate. The shape that avoids it is the nested pattern — `if let Disposition::Excluded { by: ExcludeIndex::Authored(index) } = …` — which the plan does not spell.

**Recommendation: fix**, by writing the nested pattern into line 31 and adding the index-to-pattern resolution to the sentence, so the byte-identical-message claim at line 60 has a stated mechanism rather than an inferred one.

### P17 — two public-surface edits the reserved-names move requires are unnamed — **minor**

P7's remedy was to name the `lib.rs` lines the retirement touches. The fold's new migration targets bring two more that no item names:

- `crates/giwri-lore/src/lore_store.rs:72` is `pub const ENGINE_STATE_DIRECTORY: &str = ".giwri";`, re-exported at `crates/giwri-lore/src/lib.rs:54` and consumed from another crate as `giwri_lore::ENGINE_STATE_DIRECTORY` (`crates/giwri-cli/src/ritual_command.rs:1505`, `crates/giwri-cli/src/error_code.rs:935` — both inside those files' test regions, which begin at `:945` and `:261`). Design line 38 leaves the choice open ("a re-export or a deletion") and phase-2 line 73 says only "replace … with imports"; either choice edits `giwri-lore`'s `lib.rs` line and, on the deletion route, two call sites in another crate.
- `crates/giwri-domain/src/lib.rs:1-3` is a crate doc that enumerates what the crate holds — "identities, digests, content refs, logical paths, principals, authority, observations, time, tree, and record". Adding a `reserved` module leaves it incomplete, and phase 3's doc item (line 85) names `scope.rs`, `capture_walk.rs` and `authority.rs` module docs but not this one.

**Recommendation: fix** — pick the re-export or the deletion in the Design bullet rather than leaving it to the executor (the re-export is the smaller public-surface change and keeps `giwri-lore`'s own vocabulary intact), name `crates/giwri-lore/src/lib.rs` in the phase-2 item on whichever route, and add `crates/giwri-domain/src/lib.rs`'s crate doc to the phase-3 item.

### P18 — the phase-4 grep can never pass as written — **minor**

Phase-4 line 94: ``grep -rn '"\.giwri\|"\.git"' crates/*/src`` → only `crates/giwri-domain/src/reserved.rs` and test regions". The first alternative lost its closing quote in the fold (round 1's snapshot had `'"\.giwri"\|"\.git"'`), so it now matches any literal *beginning* `.giwri` — including `".giwri-publish."` at `crates/giwri-engine/src/publish_mutation.rs:86` and `".giwri-reclamation.lock"` at `crates/giwri-engine/src/runtime_cache_reclamation.rs:951`, which Design line 38 explicitly keeps ("they are untouched"). The item's own stated outcome is therefore unreachable, which is the class round 1's P10 raised against a vacuous validation item, in its opposite form.

**Recommendation: fix** — ``grep -rn '"\.giwri"\|"\.giwri/\|"\.git"\|"\.git/' crates/*/src``, which is the pattern that matches what the rule matches, and name the two sibling literals as expected non-hits so the executor is not left judging.

### P19 — "eleven" false positives is eight — **minor**

Design line 39: "a substring extension reports seventeen production hits of which eleven are `self.git`, `registry.giwri`, and the sibling names above". Seventeen is right; eleven is not. Enumerated on `1866f7e` the three named shapes are eight hits: `self.git` ×2 (`crates/giwri-engine/src/capture.rs:339`, `:361`), `registry.giwri` ×4 (`crates/giwri-lore/src/lore_store.rs:1062`, `crates/giwri-store/src/durable_content_index.rs:25`, `crates/giwri-store/src/durable_registry.rs:120`, `:136`), the sibling names ×2 (`publish_mutation.rs:86`, `runtime_cache_reclamation.rs:951`). The remaining nine are genuine spellings: `scope.rs:32` counts twice (once per name), `authority.rs:95`, `publish.rs:2240`, `lore_store.rs:72`, `git_provenance.rs:554`, and the three template lines. The number is inherited from round 1's P2, which made the same arithmetic slip while listing the hits correctly.

**Recommendation: fix** — "of which eight", with the three shapes as they stand. Trivial, but it is the measurement the bullet uses to justify changing the rule's shape, and P13 now makes that justification load-bearing.

### P20 — "repoint `reserved_name_policy.rs`" is a no-op under the plan's own commitment — **minor**

Design line 37 commits that "`lib.rs` keeps `ENGINE_RESERVED_CAPTURE_SEGMENTS` at its current public path", and `crates/giwri-engine/src/reserved_name_policy.rs:11` imports exactly that path: `use giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS;`. So there is nothing to repoint, and Design line 38's "(path change only)" describes a change that the preceding bullet has just made unnecessary. The file does carry three doc references to the constant (`:6`, `:15`, `:55`) that arguably want a sentence about the new home, but phase 3's doc item does not name it either.

**Recommendation: fix** — drop "repoint `reserved_name_policy.rs`" from line 73 and say in line 37 that the preserved `lib.rs` path is what leaves its importer untouched (which is the bullet's point), moving any doc-comment update to the phase-3 item.

### P21 — the parent's fold note attributes the correction to the wrong decision — **minor**

The fold's parent edit is in decision **2** — the "Engine-reserved / Project-reserved" bullet under `2. **Every node gets a disposition.**` (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md:15`), which is where `git show 60b2f88` places the hunk and which decision 1 (`:14`, "The default flips") does not discuss. But the parent's `## Review history` now reads "Slice 1's round 1 (same day) found that **decision 1** still placed the engine-reserved names' single home in `giwri-definition` … and **decision 1** now says so", and this slice's own `## Review history` repeats the attribution ("The parent's decision 1 is corrected to match"). This slice's `Scope` and `Consumes` lines have it right ("the engine-reserved half of decision 2"), as does the parent's slices table.

**Recommendation: fix** — both occurrences read `decision 2`. The edit is in the parent plan and in this plan's history section, neither of which is executed, so it is bookkeeping; it is worth doing because slice 2's `Consumes` line will cite these decision numbers to find the project-reserved half.

---

## Questions

None. Both of round 1's questions are answered above, and nothing in this round turns on a premise I could not settle by reading the snapshot.

---

## What was verified and held

All on `60b2f88` / `1866f7e`:

- **The seven-rule list is `CaptureBoundary::participation`.** Rule by rule against `capture_walk.rs:269-291`, as set out under P6. The ordering questions the two sibling slices depend on — excludes before the whole-root arm, `EmptyGrant` before the include scans — both reproduce today's answer.
- **`conjoin`'s re-derivation still holds under the new wording.** `capture_walk.rs:334-340` is `(Skip, _) | (_, Skip) → Skip`; `(Take, Take) → Take`; `_ → Traverse`, and line 28's four-state table is that function composed with the mapping over all sixteen pairs. The phase-1 item at line 65 asks for the exhaustive table and for the "never answers `Unmapped`" property, both of which are checkable.
- **The predicate equivalences are complete on the stated domain.** The table under P3, plus the pre-check order at `capture_refinement.rs:214-220`, `:221`, `:233-239`, `:239`.
- **`covers` is the right thing to move and `path_overlap.rs` is a coherent home.** No existing equivalent there; defined purely over `capture_containment`; `capture_walk.rs:270-275`'s closure is `covers` exactly, not the symmetric `is_some()` relation that `grant_reaches` uses at `:168-170`.
- **`giwri-domain` can hold the module.** `from_canonical_static`'s `&'static str` signature, the dependency edges, the no-I/O rule at `docs/engineering-rules.md:289-294`, and the forbidden-module-name list at `scripts/rules-check.sh:21`.
- **The matcher's negative cases.** All eight false-positive shapes on the tree are rejected by the rule as specified, including the two that only differ from `.giwri` by a following character; `"registry.giwri"` genuinely does not match, because the rule tests the literal's content rather than a substring of it.
- **`giwri-threshold` is unaffected.** Its one `.giwri` mention (`crates/giwri-threshold/src/anchored_walk.rs:66`) is a `//!` doc comment the mask removes, which is what keeps the single-spelling claim compatible with the crate's dependency ban (`docs/engineering-rules.md:264-278`) — it could not import the constant if the rule reached it.
- **`Participation`'s blast radius is one line.** `crates/giwri-engine/src/lib.rs:351` is the only occurrence outside `capture_walk.rs` in the workspace.
- **The `DEFERRED.md` choreography is consistent.** Phase 0 `Pending`, phase 2 strike beside the edit that falsifies the clause (`capture_refinement.rs:49-53`), phase 3 `Completed`; all statuses in the format comment's vocabulary at `DEFERRED.md:10`; the prerequisite at `:495` is discharged by phase 0's first item; the plan closes the entry by its first named option at `:494`, as the Scope claims.
- **Every named script exists** — `scripts/check.sh`, `dylint.sh`, `portable-check.sh`, `complexity.sh`, `rules-check.sh`, `rules-check.test.sh`, `coverage.sh` — and `0.4.0` is the tree's schema version (`crates/giwri-definition/src/grammar/documents.rs:23`), so the "measured on the `0.4.0` tree" framing is accurate.
- **The template conversion does not move the written bytes**, so the template's own guard (`init_command.rs:281-300`) is unaffected. (The item that performs it is still P14.)
- **Layout.** `## Review history` is the last H2; the only lexicon hit above it is the conventional `**Date:**` revision note; no checklist item carries a finding id, round number, or pointer into another plan's execution state; 32 unticked items, within the process's ~30-item slice guidance.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 3 → 1. Falling, and the one that remains (P13) is on the same decision as two of round 1's three. |
| **New findings per round, all severities** | 12 → 9. Falling, but slowly, and the mix shifted: round 1 spread across both halves, round 2 is 9 of 9 on the reserved-grammar half. The relation half produced no finding in this round. |
| **Second-order share** | 9 of 9 by the process's definition — every new finding cites text the fold introduced. That number overstates the fold's fault, because the fold rewrote the entire reserved-grammar half, so any finding there is second-order by construction. The honest subset is **3 of 9 genuinely caused by the fold** (P13, the matcher's effect on the fixture it inherited; P18, the grep pattern the fold loosened; P20, an instruction the fold's own commitment made a no-op); the other six restate or inherit defects the fold carried across (P14, P15, P16, P17, P19, P21). Either number is at or above the "roughly half" threshold. |
| **Checklist item count** | 28 → 32. Growing, though modestly and entirely from the fold's own precision items rather than from new scope. Watch it; a second round of growth on a slice cut for size would be the split signal again. |
| **Premise failures** | None. Every round-1 premise I re-checked held, and the fold's own "every premise re-checked and held" note matches what I found. Round 1's one arithmetic slip (P19's "eleven") is a miscount inside a correct enumeration, not a false premise. |
| **Findings per decision** | The boundary-relation decision: **0** this round, 6 across the line, all closed. The "give the reserved names one home and hold it with an extended `rules-check.sh` rule" decision: 4 in round 1 (P1, P2, Q1, Q2) and **7** in round 2 (P13, P14, P17, P18, P19, P20, P21). Eleven findings on one decision, past the threshold of three by a wide margin, with a blocker in each round. |
| **Unmeasured premises** | None. Everything here is decidable by reading the tree; the one measurement in play — the seventeen-hit scan — I re-ran, and the only correction is arithmetic. |

**Recommendation: question the decision.**

The process's own rule applies literally here: "Before raising the third finding against one decision, the reviewer asks whether the decision is the defect." This is the eleventh. The relation half of the slice — which is what the Scope calls the slice, what `DEFERRED.md` asks for, and what slices 2 and 3 consume — is converged on my reading: every round-1 finding against it is closed against text I checked, and a fresh pass produced nothing new. The reserved-grammar half has produced a blocking finding in each of two rounds, and both times the blocker was the same thing: the `rules-check.sh` rule will not carry these two names on the terms the plan wants (one rule, one exclusion list, existing fixtures untouched).

The decision to question is not "should the names have one home" — that one is settled, cheap, and correct: `giwri-domain` holds the constants, five production sites import them, and nothing else in this round argues against it. It is **"must this slice also extend `rules-check.sh` to hold it?"** The repository's own answer elsewhere is that a rule is added when its absence has cost something; here the constants have never existed in one place, so there is no re-fragmentation to prevent yet, the manifest-name precedent the plan leans on is a name with different lexical properties, and P14 shows the rule cannot see the largest spelling site in the workspace anyway. Round 1's convergence assessment named this seam and declined to recommend acting on it; a second round of findings concentrated entirely on one side of it is the evidence that changes the call.

Two concrete forms, for the maintainer:

1. **Drop the `rules-check.sh` extension from this slice** (Design line 39, phase-1 line 63, phase-2 line 74, phase-3 line 86, phase-4 lines 92 and 94). The constants and every import still land; the guard becomes its own small plan or a later slice, which can decide at leisure whether the manifest name and the reserved segments want one filter or two. This closes P13, P18 and P19 by deletion and reduces the slice to about 26 items, all behaviour-preserving. It is the option round 1 called defensible and I now think is the right one.
2. **Keep the rule and fix it as P13 specifies** — per-name match modes, the URL fixture pinned, "one rule" replaced with what is actually shared. This is a real fold, not a wording change, and it puts the rule's shape under review for a third round while the relation half waits.

Either way the remaining findings (P14–P17, P20, P21) are a single editing pass. If the maintainer takes option 1, the next round has a plan whose open findings are all minor and whose blocking count is zero, which is where "freeze and execute" becomes available.
