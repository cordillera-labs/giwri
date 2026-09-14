# Plan review round 2 — `agent-plans/2026-09-09-anchored-walk-to-threshold.md`

**Plan:** `agent-plans/2026-09-09-anchored-walk-to-threshold.md` ("the descriptor-anchored walk moves to the crate that owns the boundary")
**Snapshot:** plan read at `a2a84b0` on `plans/anchored-walk-to-threshold`, worktree `/home/sonic/Projects/Alex/giwri-fsplan`; the tree it must be true of is `c690984` (`main`)
**Round:** 2 (round 1 record: `agent-plans/2026-09-09-anchored-walk-to-threshold-review-round-1.md`, immutable; spike: `agent-plans/2026-09-09-publish-partial-without-tamper-spike.md`)
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (prose; `workflows/plan-review/PROCESS.md` does not exist)
**Verdict:** `findings` — 13 new findings (2 blocking, 6 major, 5 minor), 2 questions. Nine of round 1's fourteen findings are genuinely resolved; five are partly resolved; none is unresolved.

The fold is honest work. The spike's central claim is true — I read the in-module test at `anchored_walk.rs:2132` and it does assert `"left exactly as it is"` — and D8's measured claim survives an exhaustive search: outside `giwri-engine`, `NodeState` and `ReservedNamePolicy` are named nowhere at all. Nothing in this round overturns the plan's thesis.

What this round finds is that the fold traded one under-counted edit class for another. Round 1's blocking findings were all of the form "the plan says nothing changes outside X, and here is a thing outside X that changes." D6 — added *after* round 1 and reviewed by nobody — reintroduces that exact defect at four times the scale: renaming `EnginePrivateLocation` touches **83 occurrences across 12 files**, ten of them engine modules the plan never counts, against a Scope sentence that still reads "Outside it, one Publish test is rewritten." And the two lists of "four edit classes" — one in Scope, one in Risks — now disagree with each other, with Risks still naming a feature gate that D5 deleted.

---

## Round 1 finding transitions

| finding | claimed | verdict | evidence |
| --- | --- | --- | --- |
| F1 `AFTER_MKDIR` cannot cross a crate boundary | fixed | **resolved** | D5 settles it by measurement rather than by design choice. I verified the spike's load-bearing claim myself: `anchored_walk.rs:2132 fn a_directory_replaced_between_its_creation_and_its_proof_is_not_given_a_mode` sets `AFTER_MKDIR`, and at `:2160-2164` asserts `refused.error().to_string().contains("left exactly as it is")` — the string the Publish test loses. It is `#[cfg(test)]` and in-module, so it travels. Item 2.7 carries the seams. Two residuals: N10 (three seams named, four exist) and N9 (the disposition row below still describes the *superseded* D5). |
| F2 move list incomplete; grep misses `use` continuation lines | fixed | **partly resolved** | Item 2.1 now cites declarations with line numbers, and every one I checked is exact: `:491 pub struct Directory`, `:502 pub struct HeldNode`, `:528 pub(crate) struct AnchoredDirectory`, `:154 pub enum NodeState`, `:208 pub(crate) struct NodeIdentity`, `:324 pub struct AccessState`, `:314 pub const ACCESS_BITS`, `:341 pub enum NodeCreation`, `:379 pub enum Created`, `:476 pub enum Exchanged`. But it is still a *partial* enumeration closed with "the free functions", and round 1's recommendation — state it as "everything in `:1`–`:1774` except the named exceptions" — was not taken. D6 makes that closed form strictly easier: with `EnginePrivateLocation` moving, the exception set is one item (`ReservedNamePolicy`), so the shortest true statement of the move list is now one clause. |
| F3 28 `posix::` sites, no checklist item | fixed | **resolved** | Item 3.7 performs the respelling and is named as an edit class. `grep -c "posix::" crates/giwri-engine/src/anchored_walk.rs` → `28`, exact. The destination's precedent holds: `grep -c "nix::" crates/giwri-threshold/src/process.rs` → `12`. |
| F4 item 4.1 not executable; `docs/` names no module | fixed | **resolved** | `grep -rn "anchored_walk" docs/` still exits `1` with no output. Item 4.1 is now a decision ("whether §5.1 should now name the mechanism's crate") with a recommendation, which is executable. |
| F5 26 `pub(crate)` widenings; two engine-vocabulary names; `lib.rs:328` comment false | fixed | **partly resolved** | Item 3.4 widens and item 3.2 rewrites the comment — both real. But the fix is scoped to `pub(crate)` only. The production half also holds **44 already-`pub` items** (`awk 'NR<1775' … \| grep -cE '^ *pub (fn\|const fn\|struct\|enum\|const\|type\|mod)'` → `44`), which become `giwri-threshold` public API the instant the module is declared `pub mod`, with no D7 pass and no narrowing item — N7. And F5 named **two** engine-vocabulary methods; item 2.8 names one — N4. |
| F6 `EnginePrivateLocation` undecided; `DEFERRED.md:503` already decided it | fixed | **partly resolved** | It is decided now (D6), which closes the "undecided" half. The ground it is decided on does not survive reading the entry — N5 — and checklist item 4.4 asserts an outcome the move does not produce. Note also that round 1's own premise was loose and the fold inherited it: BCAW-M4 sits under **"Carried with it"** in `DEFERRED.md:503`, not under "What was decided", which concerns only whether `publish.rs` stays one module. It is a carried finding, `Status: Pending` — not a ratified decision there is anything to "overturn". |
| F7 D3's "keep their spelling" cannot hold; `lib.rs:332` is ungated | fixed | **resolved** | D8 dissolves the gating question by deleting the line rather than splitting it. The path it relies on is real and unconditional: `crates/giwri-cli/Cargo.toml:23 giwri-sandbox = { path = "../giwri-sandbox" }` in plain `[dependencies]`, and `giwri-sandbox` declares `giwri-threshold` unconditionally. The evidence-table row at plan:26 now carries the gate. |
| F8 `Status: Not Started` with items already applied | fixed | **partly resolved** | Items 4.3 and 4.4 are ticked with `_(done at authoring…)_` notes, which removes the silent inconsistency. `**Status:** Not Started` at plan:4 is still literally false for a plan with two completed checklist items — F8's recommendation was to "set the status honestly" — N13. |
| F9 "~1,250 production lines" is 1,585–1,716 | fixed | **partly resolved** | Risks:218 carries the corrected range. D6 settled which end of it applies and the range was not collapsed — N11. |
| F10 "three tests" is two | fixed | **resolved** | Item 2.2 says **two**. Both exist: `anchored_walk.rs:2360 the_reserved_name_policy_agrees_with_the_authored_capture_vocabulary` and `:2399 the_byte_slice_reserved_name_check_agrees_with_the_str_one_and_never_panics`. |
| F11 `coverage.sh` takes no arguments; `check.sh` already runs it | fixed | **resolved** | Item 5.3 states it and cites `check.sh:33`; verified `grep -n "coverage.sh" scripts/check.sh` → `33:./scripts/coverage.sh`. Item 5.6 compares figures with "no second run". |
| F12 `nix` features: wider in seven, missing `dir` | fixed | **resolved** | Item 3.9 is the one-word change. |
| F13 two `crate::` intra-doc links break | fixed | **resolved** | Item 3.6 exists. Both sites confirmed in the production half: `:58 [`crate::publish`] and [`crate::capture_walk`]` and `:1192 crate::runtime_cache_reclamation`. |
| F14 `git_provenance.rs:716` is the stronger cause | fixed | **resolved** | Row at plan:33 leads with it. Verified `lib.rs:205 mod git_provenance;` (ungated) and `git_provenance.rs:716 let output = giwri_threshold::process::collect_output(`. |

**Net: 9 of 14 genuinely resolved, 5 partly resolved, 0 unresolved.** No finding is reopened; the five partials are carried as new findings N4, N5, N7, N11, N13 rather than as reopenings, because in each case the fold closed the defect round 1 described and the residual is a different one.

---

## New findings

### N1 — Renaming `EnginePrivateLocation` touches 83 sites in 12 files, and no checklist item performs it

**Severity:** blocking

**Defect.** Scope:5 says: "Nothing else in the moved body changes. **Outside it, one Publish test is rewritten** to force its outcome from real filesystem state." D6, added after round 1, renames `EnginePrivateLocation` to `AnchoredLocation`. That type is named 83 times outside the moved body, across twelve files — ten of them `giwri-engine` modules that are *not* consumers of `anchored_walk`'s other names and whose only change would otherwise have been nothing at all. This is round 1's F3 in a new place: an edit class with no checklist item, hidden behind a sentence that says the outside is untouched. F3 was blocking at 28 sites in one file; this is 83 sites in twelve.

Phase 3 does not cover it. Item 3.1 rewrites *imports* in sixteen consumer modules; item 3.3 repoints `giwri-cli`'s two sites and one doc link; item 3.4 renames "any that carry engine vocabulary" among the `pub(crate)` items being widened. None of the three reaches `hermetic_provider.rs`'s twenty-one uses of the type in signatures and constructors, or `hermetic_store_conformance.rs`'s six.

**Evidence.**

```
$ grep -rn "EnginePrivateLocation" crates/ | grep -v "anchored_walk.rs" | wc -l
83
$ grep -rln "EnginePrivateLocation" crates/ | grep -v anchored_walk
crates/giwri-cli/src/content_substrate.rs
crates/giwri-cli/src/reclaim_command.rs
crates/giwri-engine/src/provider_neutrality_conformance.rs
crates/giwri-engine/src/hermetic_store_resolution.rs
crates/giwri-engine/src/lib.rs
crates/giwri-engine/src/hermetic_store_conformance.rs
crates/giwri-engine/src/hermetic_blob_cache.rs
crates/giwri-engine/src/hermetic_provider.rs
crates/giwri-engine/src/hermetic_store_least_authority_conformance.rs
crates/giwri-engine/src/hermetic_conformance.rs
crates/giwri-engine/src/hermetic_least_authority_conformance.rs
crates/giwri-engine/src/runtime_cache_reclamation.rs
```

Four of those twelve do not appear in the sixteen-consumer list at all as importers of anything else, and one of the renamed sites is a **public** engine function's return type:

```
crates/giwri-engine/src/runtime_cache_reclamation.rs:221:pub fn provider_cache_root(project_root: &Path) -> EnginePrivateLocation {
crates/giwri-engine/src/runtime_cache_reclamation.rs:237:pub fn provider_cache_root_anchored(anchored: &ProjectAnchor) -> EnginePrivateLocation {
```

so the engine's own public API changes shape, in a plan whose thesis is "the only observable difference is which crates can reach it".

**Recommendation:** `fix`. Amend Scope:5 to state what actually changes outside the moved body — the Publish test **and** an 83-site type rename across twelve files, ten of them engine modules — and add a checklist item in phase 3 that performs it, with the count, so a reviewer can confirm the hunks are a rename and nothing else. The rename is still the right call; what is wrong is that the plan promises a diff it will not deliver, which is the precise failure Risks:224 says the plan is shaped against.

---

### N2 — The plan says all four of round 1's questions were settled; three were not, and two checklist items are unexecutable because of it

**Severity:** blocking

**Defect.** Plan:255 states: "**Questions carried to the owner:** all four were settled on 2026-09-09, D5 by measurement … and the rest by ratification." Q1 was genuinely dissolved by D5. Q2, Q3 and Q4 are not answered anywhere in the plan, and the checklist items they were asked about are unchanged from the version round 1 read.

- **Q2** asked from *what output* the executor records per-crate coverage figures, given that `scripts/coverage.sh` prints a per-file table and enforces a workspace-wide gate. Item 1.6 still reads "record both crates' figures" with no source named, and item 5.6 compares against those unspecified figures. An executor reaches item 1.6 and stops.
- **Q3** asked whether the sandbox-side compile witness should be a `#[cfg(test)]` item in the library or an integration test under `crates/giwri-sandbox/tests/`, noting that an unused import is denied at `-D warnings` so the witness must *construct* a `Directory`. Item 1.5 still says `#[cfg(test)]` use, without saying use *how*.
- **Q4** asked whether the new rules-check assertion is deliberately scoped to one crate. Item 1.2 is unchanged and says nothing about scope.

**Evidence.** The claim, and the three unchanged items:

```
agent-plans/2026-09-09-anchored-walk-to-threshold.md:255: … all four were settled on 2026-09-09 …
:168 - [ ] Add a `scripts/rules-check.sh` assertion that `crates/giwri-threshold/Cargo.toml` names no `giwri-` crate …
:171 - [ ] Add a compile-level witness … a `#[cfg(test)]` use of `giwri_threshold::anchored_walk::Directory` inside `giwri-sandbox`.
:172 - [ ] Run `scripts/coverage.sh` (no arguments) before any move and record both crates' figures …
```

The gate flags that make Q2 a real question, unchanged:

```
scripts/coverage.sh:48-54: cargo llvm-cov --workspace --all-features --lib \
  --fail-under-functions 100 --fail-under-regions 99 --show-missing-lines
```

— no per-crate total is printed by that invocation, and `--fail-under-lines` is deliberately absent (the lcov pass at `:56-` replaces it).

Q3 is at least *feasible* as written — `crates/giwri-sandbox/Cargo.toml:41-42` already has `tempfile` in `[dev-dependencies]`, so a library-side witness can build a real `Directory` — but the plan does not say that, and Q3's actual question (library vs `tests/`) is still open.

**Recommendation:** `fix`. Either answer the three questions in the decision record, or delete the sentence at :255 and carry Q2–Q4 forward honestly as open. The sentence as written tells the next reviewer three settled questions exist to audit, and tells the executor three unexecutable items are ready to run.

---

### N3 — Scope's four edit classes and Risks' four edit classes are different lists, and Risks still names a class D5 deleted

**Severity:** major

**Defect.** The plan states its reviewer-acceptance rule twice, in two places, with two different contents, and says of it "A hunk that is none of those four is a defect." The two lists cannot both be that rule.

Scope:5 — platform-crate respelling; `pub(crate)` widening; **two renames**; two intra-doc links.
Risks:222 — "the `posix`-to-`nix` respelling, the twenty-six visibility widenings, **the tamper seams' feature gate**, and two intra-doc links."

Risks names a *feature gate* as one of the four unavoidable edits. D5 removed it: "**no `testing` feature is needed on `giwri-threshold` under any option**. The boundary crate stays dependency-free and hook-free" (plan:87-89), and item 2.7 says in terms "No feature is added to `giwri-threshold`." So Risks' third class does not exist, and the class that *does* exist — the renames, which N1 shows is the largest of the four by site count — appears in neither Risks' enumeration nor its count.

**Evidence.** The three passages, all in the current text at `a2a84b0`:

```
:5   … and two intra-doc links break. Nothing else in the moved body changes.
:88  … So **no `testing` feature is needed on `giwri-threshold` under any option.**
:182 … No feature is added to `giwri-threshold`, and its dependency-free surface is unchanged.
:222 … the `posix`-to-`nix` respelling, the twenty-six visibility widenings, the tamper
     seams' feature gate, and two intra-doc links. … A hunk that is none of those four is a defect.
```

`git show a2a84b0` rewrote the decision record and left the Risks paragraph carrying the superseded option.

**Recommendation:** `fix`. Keep one list, in Risks (where the acceptance rule lives), and make it the true one after N1 and N4: the respelling, the visibility changes, the renames with their real site count, and the intra-doc links. Scope should point at it rather than restate it.

---

### N4 — The in-body rename class is under-counted: three engine-named items and four doc references, not one method

**Severity:** major

**Defect.** Item 2.8 renames `open_engine_private_beneath` to `open_beneath`, and D7 names that one method as the example. There are three items carrying `engine_private` in their names, and four doc-comment references to them that go stale with the rename. Round 1's F5 explicitly named **two** of the methods; the fold kept one. `AnchoredDirectory::create_engine_private_beneath` is not reached by item 3.4 either, because it has no consumer outside the module (`grep` finds it only inside `anchored_walk.rs`), so it is not one of "the `pub(crate)` items the engine still consumes" that item 3.4 widens and renames. It falls through every item in the checklist.

**Evidence.**

```
crates/giwri-engine/src/anchored_walk.rs:1336:    pub(crate) fn open_engine_private_beneath(root: &Path, relative: &Path) -> io::Result<Self> {
crates/giwri-engine/src/anchored_walk.rs:1353:    pub(crate) fn create_engine_private_beneath(root: &Path, relative: &Path) -> io::Result<Self> {
crates/giwri-engine/src/anchored_walk.rs:1357:    fn engine_private_beneath(root: &Path, relative: &Path, creating: bool) -> io::Result<Self> {
```

The four references that name them in prose or as intra-doc links:

```
:1351:    /// As [`Self::open_engine_private_beneath`], and additionally whatever the
:1573:/// through [`AnchoredDirectory::open_engine_private_beneath`] rather than
:1663:    /// As [`AnchoredDirectory::open_engine_private_beneath`].
:1672:    /// As [`AnchoredDirectory::create_engine_private_beneath`].
```

`grep -rn "create_engine_private_beneath" crates/` returns only lines inside `anchored_walk.rs`, confirming it is invisible to item 3.4's "still consumes" test.

**Recommendation:** `fix`. Name all three in item 2.8 with their line numbers and the four doc references, and say what the private `engine_private_beneath` becomes. One sentence; it is the item that makes the rename class enumerable, which is what Risks:222 promises a reviewer.

---

### N5 — D6's ground does not survive reading `DEFERRED.md:503`, and item 4.4 records an outcome the move does not produce

**Severity:** major

**Defect.** D6 says it "**overturns BCAW-M4** … the entry answered a different question. BCAW-M4 was deciding whether to split `publish.rs` and its neighbours *within the engine*, and concluded the type was 'the separable piece if that file grows again'. Separable from `anchored_walk` inside one crate is not the same claim as belonging to a different crate."

Two things in that are not what the entry says.

First, BCAW-M4 is not a decision. `DEFERRED.md:503` is the **"Carried with it:"** bullet of the "Decomposition of the publish module (2026-09-04)" entry — a list of findings from later reviews that should be done in one pass over that module. The entry's **"What was decided:"** bullet (`DEFERRED.md:498`) concerns only whether `publish.rs` stays one module; it does not mention `EnginePrivateLocation`. Its `**Status:** Pending`. There is no ratified decision here for D6 to overturn, and the plan asserting one — three times, in D6, in item 2.8 and in the fold note at :257 — misdescribes the record it cites. (Round 1's F6 made the same error first — "`DEFERRED.md:503` (BCAW-M4) already decided it" — and the fold inherited it without re-checking the premise, which §2's between-rounds step 1 exists to prevent.)

Second, the entry's substance points *against* the shape D6 produces, not merely at a different scope. Its argument is that `EnginePrivateLocation` "needs none of the descriptor discipline around it, and is the separable piece". D6 moves it into `crates/giwri-threshold/src/anchored_walk.rs` — the same single module as `AnchoredDirectory` and `Directory`, in a new crate. The cohabitation BCAW-M4 flagged is preserved exactly; only the crate changes. So item 4.4 — "Add BCAW-M4's `EnginePrivateLocation` sentence to the `DEFERRED.md:503` entry's record once D6 is executed, **so the separable piece is recorded as having stayed separable**" — records something the move does not do. It was separable before and it is separable after; nothing about that property changed, and the finding is neither discharged nor narrowed.

**Evidence.** The entry, quoted from the tree:

```
DEFERRED.md:498: - **What was decided:** `crates/giwri-engine/src/publish.rs` stays one module for now. …
DEFERRED.md:503: - **Carried with it:** Findings from the same review and the one after it … BCAW-M4:
  `anchored_walk.rs` carries the `Directory` descriptor primitive, the `AnchoredDirectory`
  verified chain, `ReservedNamePolicy` and the free functions in one module, which its own doc
  comment argues for as one cohesive primitive — but `EnginePrivateLocation` is a
  root-and-remainder path composition that needs none of the descriptor discipline around it,
  and is the separable piece if that file grows again.
DEFERRED.md:506: - **Status:** Pending
```

**Recommendation:** `fix`. Restate D6's ground as what it is: BCAW-M4 is a *pending carried finding* about module cohesion inside `anchored_walk.rs`, and this plan neither discharges nor contradicts it — it relocates the file the finding is about, and the finding survives the relocation with its target path updated. Rewrite item 4.4 to record that, rather than to claim a separability the move does not deliver. If the owner *wants* BCAW-M4 discharged, the way to do it is to land `AnchoredLocation` in its own module beside `anchored_walk` in the destination crate, which costs one file and would make D6's claim true.

---

### N6 — D6 and D7 give opposite answers for `EnginePrivateLocation`, and D6 quotes only the paragraph that supports moving it

**Severity:** major

**Defect.** D7's rule is one question: "does this thing know anything about GIWRI, or only about the kernel?" D6 quotes the type's documentation to argue it is pure mechanism — and quotes the *second* paragraph of a doc whose first paragraph says the opposite. The type's stated contract is that its `relative` half **is `.giwri/runtime`**, composed from the engine's own constants. That is GIWRI vocabulary in the type's defining invariant, not merely in its name — and by D7's test, applied honestly, the type stays.

The same applies to the method D7 names as its clean example. `open_engine_private_beneath`'s documented refusal condition is justified by an engine property, not a kernel one.

**Evidence.** The doc D6 quotes half of, in full at `anchored_walk.rs:1560-1573`:

```
/// Where an engine-private directory is: a root somebody named, and the
/// remainder the engine composed beneath it.
///
/// The split is the whole content of the type, and it exists because the two
/// halves carry different authority. The root is a claim — an operator ran
/// `giwri` against this project, or a conformance harness pointed the engine at
/// this directory — and a claim is honoured, links and all, because a project
/// reached through a symbolic link is still that project. The remainder is
/// nobody's claim: it is `.giwri/runtime` and the names beneath it, spelled out
/// of this crate's own constants, so the only thing that may stand at any
/// component of it is the directory the engine put there.
```

D6 quotes only from "Carrying the two together is what lets every consumer resolve the remainder…" (`:1572`) onward.

And the method:

```
anchored_walk.rs:1331: /// Returns `InvalidInput` when `relative` is not a sequence of ordinary
anchored_walk.rs:1332: /// names — an engine-composed remainder never contains `..`, a root, or a
anchored_walk.rs:1333: /// prefix, and one that appears to is a caller fault rather than a path to
anchored_walk.rs:1334: /// resolve …
```

**Recommendation:** `fix`. This is the owner's call and D6 is defensible — a `{trusted root, untrusted-composition remainder}` pair *is* a general boundary shape, and `.giwri/runtime` is an example in the doc rather than a constraint in the code. But the plan must say that, because as written D6 and D7 contradict each other on the one item both are about, and the contradiction is hidden by a partial quotation. The fix is a sentence in D6 acknowledging the first paragraph and stating why the doc's `.giwri/runtime` example is not part of the type's contract — plus a rewrite of the moved doc to drop the engine-specific paragraph, which is an edit inside the moved body that no edit class currently admits.

---

### N7 — D7's test is applied to the wrong set: 44 already-`pub` items get no pass, and the genuinely ambiguous items are private consts D7 never reaches

**Severity:** major

**Defect.** Round 2's brief asks whether D7 produces a determinate answer for all twenty-six `pub(crate)` items. It very nearly does — I applied it and got a clear answer for twenty-four of them (the `NodeIdentity` predicates, the `AnchoredDirectory` operations and the four `#[cfg(test)]` seams are all kernel-only; the two `EnginePrivateLocation` methods are decided by D6). But that is the wrong question, because the twenty-six are not the set that determines the boundary crate's surface, and they are not where the ambiguity lives.

**(a) The 44 `pub` items.** `anchored_walk`'s production half declares 44 items already `pub`. In `giwri-engine` they are invisible outside the crate, because `lib.rs:198` declares `mod anchored_walk;` privately and `lib.rs:332` re-exports exactly three names. The moment the module is `pub mod anchored_walk` in `giwri-threshold` — which it must be, or the move accomplishes nothing — all 44 become the boundary crate's published API, including items no consumer names (`Directory::filesystem_root`, `Directory::still_names`, `HeldNode::identity`, `Exchanged`). D7's stated bound is that items "widen only as far as what the engine genuinely consumes"; that bound is unenforceable against items that need no widening, and the checklist contains no item that narrows them. The crate's own documentation is the thing at stake — round 1 quoted it: "what keeps the crate from becoming the dumping ground its position invites."

**(b) Two GIWRI-policy constants D7 does not reach.** Both are private `const`s, so neither is among "the twenty-six `pub(crate)` items" item 2.3 enumerates, and both encode GIWRI semantics rather than kernel facts — one of them says so in its own doc, citing an authoritative document:

```
anchored_walk.rs:302: /// The owner-execute bit, the only mode information a tree record carries.
anchored_walk.rs:303: const OWNER_EXECUTE: u32 = 0o100;
anchored_walk.rs:305: /// The access state a directory this crate creates lands with, independent of
anchored_walk.rs:306: /// the process umask. `docs/portable-tree-and-effect-semantics.md` states it,
anchored_walk.rs:307: /// and [`Directory::create_directory`] applies it.
anchored_walk.rs:308: const FRESH_DIRECTORY_MODE: u32 = 0o755;
```

"a tree record" is GIWRI vocabulary. `0o755` is a GIWRI tree semantic that a GIWRI document defines. Applied literally, D7 says both stay in the engine — and the plan's structural invariant agrees ("anything that needs GIWRI vocabulary **stays in the engine**"). But `FRESH_DIRECTORY_MODE` is applied inside `Directory::create_directory`, which must move, so obeying the rule literally is impossible without the behavioral change the plan forbids. **These are the items where D7 is not determinate**, and they are exactly the items the plan's enumeration does not cover.

**Evidence.**

```
$ awk 'NR<1775' crates/giwri-engine/src/anchored_walk.rs | grep -cE '^ *pub (fn|const fn|struct|enum|const|type|mod)'
44
$ awk 'NR<1775' crates/giwri-engine/src/anchored_walk.rs | grep -c "pub(crate)"
26
crates/giwri-engine/src/lib.rs:198:mod anchored_walk;        # private module today
crates/giwri-engine/src/lib.rs:332:pub use anchored_walk::{EnginePrivateLocation, NodeState, ReservedNamePolicy};
```

**Recommendation:** `fix`. Two edits. (1) Extend item 2.3 to the whole declared surface — 44 `pub` plus 26 `pub(crate)` — and state the outcome as a number: how many items `giwri-threshold` publishes after the move. If the answer is "44 and we accept it", say so; if some should be narrowed to `pub(crate)` in their new home, that is a signature edit and belongs in an edit class. (2) Carve out the policy constants explicitly: D7 must say that a constant a GIWRI document defines may travel with the mechanism that applies it, because the alternative is a parameter on `create_directory` — which is the API change the plan forbids — and record that `docs/portable-tree-and-effect-semantics.md` now states a semantic the boundary crate enforces.

---

### N8 — Review residue above the strip line: thirteen "round 1" references and a section heading naming the round

**Severity:** major (process step 10)

**Defect.** Process §2 step 10 requires that stripping `## Review history` leave a guided execution plan, and the layout rule at `agent-plans/2026-08-29-plan-review-process-plan.md:84` is explicit: "**No finding id, round number, probe label, record path, or 'see Review history' appears there.**" The plan carries a round number in thirteen places above the cut at :226-230, including a `###` heading and four checklist items. This is the same defect the previous review line closed as its own N3/F7, at similar volume.

**Evidence.** Measured over the pre-cut region:

```
$ awk 'NR<226' agent-plans/2026-09-09-anchored-walk-to-threshold.md | grep -icE "round 1"
13
```

The heading and a sample of the checklist items:

```
:72  ### Raised by round 1, settled by measurement and by the owner on 2026-09-09
:75  rewritten against real filesystem state.** Round 1 raised this as blocking: the
:176 - [ ] Create … because round 1 showed the latter misses `use` continuation lines: …
:177 - [ ] Leave `ReservedNamePolicy` … (round 1 counted them; the plan said three).
:193 - [ ] Respell the platform crate … and round 1 counted twenty-eight sites.
:195 - [ ] Add `dir` … Round 1 measured the two sets: …
:199 - [ ] `docs/boundary-summon-semantics.md` §5.1 … round 1 measured `grep -rn anchored_walk docs/` as empty …
:209 - [ ] `scripts/check.sh` … Round 1 caught the plan (and its author's habit) …
```

The measurements themselves belong above the cut; their attribution to a round does not. Items 2.2 and 3.9 are the clearest cases — "(round 1 counted them; the plan said three)" and "Round 1 measured the two sets" tell an executor about the review, not about the work.

**Recommendation:** `fix`. Keep every number and strike every attribution: "with the two tests that exercise it", "the module spells `posix::` at twenty-eight sites", "`giwri-threshold`'s `nix` set is wider in seven features and missing `dir`". Rename the `### Raised by round 1…` heading to something the executor can read — `### Settled by measurement and by the owner on 2026-09-09` — and move the "how it got here" sentences into the existing `## Review history`, which already has a home for them.

---

### N9 — Two rows of the disposition table describe decisions the plan no longer holds

**Severity:** minor

**Defect.** `a2a84b0` rewrote the decision record and left the Review-history disposition table describing the superseded fold. The F1 row says D5 "recommends a `testing` feature with the racing walk tests moved" and that "the `--all-features` consequence of `check.sh:30,32` is stated" — D5 now says no testing feature is needed under any option, and the `--all-features` item was deleted. The F6 row says "D6 closes it by citing the record. **The plan was wrong to reopen a settled question**" — D6 now reopens and overturns it, and :257 says doing so was an improvement. A round-3 reviewer auditing the table against the plan gets two contradictions before reading a line of the decisions.

**Evidence.**

```
:240 | F1 … | blocking | **fixed** — D5 states the four options and recommends a `testing` feature
     with the racing walk tests moved; phase 2 gains three items, one of them red-first. The
     `--all-features` consequence of `check.sh:30,32` is stated rather than left to be discovered |
:245 | F6 … | major | **fixed** — D6 closes it by citing the record. The plan was wrong to reopen
     a settled question, and BCAW-M4 is added to `Consumes` |
```

against `:88` ("no `testing` feature is needed … under any option") and `:110` ("This **overturns** BCAW-M4").

**Recommendation:** `fix`. Rewrite both rows to the dispositions that actually hold. The history is the record the process makes immutable per round, but a fold that changes a decision must update the row it wrote, not only the decision.

---

### N10 — Item 2.7 carries "the three tamper seams"; there are four, and the fourth has a production-body injection point

**Severity:** minor

**Defect.** Item 2.7 names `AFTER_MKDIR`, `BEFORE_DESCENT` and `BETWEEN_RESOLUTIONS`. `WITHOUT_OPENAT2` is a fourth seam of the same construction — `#[cfg(test)]`, thread-local, with a `#[cfg(test)]` injection point spliced into a production function — and round 1 named all four ("`AFTER_MKDIR` is the only one of the four hooks that crosses a module boundary"). Item 2.1 lists it among the items that move, so the plan is internally inconsistent rather than unaware; the risk is that item 2.7, which is the item governing *how* seams move ("their thread-locals and their injection points"), enumerates one fewer than exists.

**Evidence.**

```
crates/giwri-engine/src/anchored_walk.rs:409:#[cfg(test)]
crates/giwri-engine/src/anchored_walk.rs:410:thread_local! {
crates/giwri-engine/src/anchored_walk.rs:419:    pub(crate) static WITHOUT_OPENAT2: std::cell::Cell<bool> = const {
```

and its injection point inside `beneath_without_symlinks`, in the production half:

```
crates/giwri-engine/src/anchored_walk.rs:1735:    #[cfg(test)]
crates/giwri-engine/src/anchored_walk.rs:1736:    let resolved = if WITHOUT_OPENAT2.with(std::cell::Cell::get) {
```

Its only consumers are in-module (`:2980`, `:2998`), so it moves cleanly — which is why this is minor rather than a repeat of F1.

**Recommendation:** `fix`. Say four, and name it.

---

### N11 — The moved-body line figure is still stated as a range D6 collapsed

**Severity:** minor

**Defect.** Risks:218 sizes the coverage risk at "roughly 1,585–1,716 production lines". Round 1 produced that range precisely because `EnginePrivateLocation`'s home was undecided: ~1,585 if it stays, ~1,716 if it moves. D6 decided that it moves. The range is now a single number, and leaving it as a range invites an executor to compare a coverage figure against a 131-line uncertainty that no longer exists.

**Evidence.** Round 1's measurement, re-derived: the production half is 1,774 lines; `ReservedNamePolicy` and its doc occupy `:96`–`:153` (58 lines) and are the only exception left after D6. 1,774 − 58 = 1,716.

**Recommendation:** `fix`. State ~1,716, with the one subtraction that produces it.

---

### N12 — `crates/giwri-engine/Cargo.toml:47` justifies two `nix` features by naming a module the crate will no longer have

**Severity:** minor

**Defect.** Item 3.8 says to "confirm the engine's `posix` alias is still needed by what remains, and drop the feature flags that only the moved code required if any become unused." It addresses the flags and not the comment above them, which justifies `fs` and `dir` by naming `anchored_walk` and describing the descriptor walk in detail. After the move that comment describes another crate's code.

**Evidence.**

```
crates/giwri-engine/Cargo.toml:47:# `fs` and `dir`: `anchored_walk` resolves one path component at a time against
crates/giwri-engine/Cargo.toml:48:# a held directory descriptor (`openat`, `fstatat`, `mkdirat`, `fchmod`,
crates/giwri-engine/Cargo.toml:49:# `symlinkat`, `readlinkat`) and lists a directory through that same descriptor,
crates/giwri-engine/Cargo.toml:50:# which is what makes the boundary walks unable to be redirected by a path
```

**Recommendation:** `fix`. Extend item 3.8 to the comment. It is one line of the item and it is where the reasoning for the destination crate's `dir` feature (item 3.9) should end up.

---

### N13 — `**Status:** Not Started` on a plan with two completed checklist items

**Severity:** minor

**Defect.** F8 offered two ways out and the fold took a third: the items are ticked with completion notes, which is the right half, but the status line still says the plan has not started. `CLAUDE.md` requires the status to track the work. "Not Started" is the one thing a plan with `- [x]` items is not.

**Evidence.**

```
agent-plans/2026-09-09-anchored-walk-to-threshold.md:4:**Status:** Not Started
agent-plans/2026-09-09-anchored-walk-to-threshold.md:201:- [x] `DEFERRED.md`: … _(done at authoring, for the same reason)_
agent-plans/2026-09-09-anchored-walk-to-threshold.md:203:- [x] Add the pointer to … _(done at authoring, in the same commit as this plan …)_
```

**Recommendation:** `fix`. The cleanest resolution is the one F8's second option named: the two pointer edits are part of authoring the proposal, not of executing it, so lift them out of the checklist into a "written with the plan" note and keep `Not Started` truthfully. That also removes two `- [x]` items an executor would otherwise scan past.

---

## What was verified and held

| Claim | Verdict | Measurement |
|---|---|---|
| **D8: `NodeState` and `ReservedNamePolicy` have no consumer outside `giwri-engine`** | **holds, exhaustively** | `grep -rn "EnginePrivateLocation\|NodeState\|ReservedNamePolicy" crates/ docs/ scripts/ DEFERRED.md` — every hit for those two names is under `crates/giwri-engine/src/` (`publish.rs`, `publish_mutation.rs`, `capture.rs`, `capture_walk.rs`, `git_provenance.rs`, `hermetic_store_resolution.rs`, `runtime_cache_reclamation.rs`, `lib.rs`). No doc link, no macro use, no `tests/` target, no other crate. Deleting them from `lib.rs:332` breaks nothing. |
| **D8: only `EnginePrivateLocation` is named outside the engine, at three sites** | **holds, exact** | `crates/giwri-cli/src/reclaim_command.rs:30` (import), `:172` (`EnginePrivateLocation::named("")`), and the doc link at `crates/giwri-cli/src/content_substrate.rs:76`. |
| **D8: `giwri-cli` can reach `giwri-threshold` with one manifest line** | **holds** | `crates/giwri-cli/Cargo.toml` `[dependencies]` declares `giwri-sandbox` unconditionally at `:23`; `giwri-sandbox` declares `giwri-threshold` unconditionally. No new layering. |
| **The spike's first accepted loss is genuinely covered in-module** | **holds** | `anchored_walk.rs:2132 fn a_directory_replaced_between_its_creation_and_its_proof_is_not_given_a_mode` sets `AFTER_MKDIR` to a racer that removes and re-creates the name, and asserts at `:2163` that the refusal message `contains("left exactly as it is")`, plus `refused.created()` and the racer's `0o700` mode surviving. It asserts exactly what the plan claims. |
| **The spike's replacement test can be landed before the move** | **holds** | Every API it needs exists and is reachable: `publish.rs:2763 let established = made.as_ref().map_or_else(NodeCreation::created, …)` is the mutation point named in item 1.3; `crates/giwri-store/src/content.rs:62 pub fn physical_identity(…)`; `crates/giwri-engine/src/materialization_cache.rs:248 pub fn root(&self) -> &Path`. Item 1.3 is executable as written. |
| The engine's Linux-only-ness is pre-existing | **holds** | `lib.rs:205 mod git_provenance;` ungated; `git_provenance.rs:716 giwri_threshold::process::collect_output(`. |
| `docs/` names no module | **holds** | `grep -rn "anchored_walk" docs/` → exit 1, no output. |
| 28 `posix::` sites; the destination spells `nix::` | **holds** | 28 and 12 respectively. |
| `check.sh` runs the coverage gate at `:33` | **holds** | exact. `rules-check.sh` is also inside it, via `pre-commit.sh:107`. |
| The dylint boundary rules are not disturbed by the move | **holds** | `lints/giwri_lints/src/lib.rs:593 boundary_rules_suspended` keys on `crate_name == "giwri_threshold"`, and the rules it suspends are the process-lifecycle ones (`END_A_GROUP`, `:643`). The moved body makes no process call, so the move neither triggers nor evades a rule. |
| The witness in item 1.5 is feasible in `giwri-sandbox`'s library tests | **holds** | `crates/giwri-sandbox/Cargo.toml:41-42` already carries `tempfile` in `[dev-dependencies]`, so a real `Directory` can be constructed there. (Which of the two shapes to use is still Q3 — see N2.) |
| Sixteen consumer modules, all in the engine | **holds** | `grep -rl anchored_walk crates/` → 18 paths: `anchored_walk.rs` itself, `giwri-engine/Cargo.toml`, and sixteen `.rs` consumers under `crates/giwri-engine/src/`. |

---

## Questions

**Q1 — Does losing the `NodeCreation::Incomplete` cross-module assertion cost a *region*?** The spike's exemption is stated for lines and functions only ("line and function coverage of that arm does not depend on it"), and `scripts/coverage.sh:53` also enforces `--fail-under-regions 99`. Reading `publish.rs:2763-2765`, the `Incomplete` arm is `map_or_else(NodeCreation::created, …)` — a function *item*, not a closure — so it probably contributes no region in `publish.rs` distinct from ones the `Fresh` path already covers. Probably is not measured, and this is the one place the plan's "the arithmetic should hold" leans on an unmeasured word. Item 5.6's comparison against step 1's figures would catch it, at the cost of a full gate run to discover it. Cheap insurance: run `cargo llvm-cov -p giwri-engine --lib` once against the replacement test in item 1.3, before the move, and record the region figure there.

**Q2 — Should `AnchoredLocation` be Linux-gated?** D2 gates the whole module `#[cfg(target_os = "linux")]`. `EnginePrivateLocation` is two `PathBuf`s and touches no syscall, so after D6 a pure path-composition type becomes Linux-only, and `giwri-cli`'s ungated `reclaim_command.rs` names it. This is moot today — the engine cannot resolve off Linux either way (evidence row at plan:33) — but it is a live constraint the moment anyone tries the musl build D2 discusses, and the plan does not say so. Is the answer "the type is gated with everything else and that is fine", or "it belongs in an ungated module of the destination crate", which would also discharge BCAW-M4 (N5)?

---

## Convergence assessment

| signal | reading |
| --- | --- |
| **Blocking findings per round** | 4 → 2. Falling, but not to zero, and both of this round's blockers are the *same defect class* as round 1's blockers (an unstated edit outside the promised set). The class is not yet closed; it has moved. |
| **New findings per round** | 14 → 13. Essentially flat. That is the signal the process treats as "the plan keeps presenting new surface faster than it is being pinned down" — but here the cause is identifiable and bounded: D6, D7 and D8 were written between rounds and no reviewer had seen them. |
| **Second-order share** | **10 of 13** (N1, N3, N4, N5, N6, N7, N9, N10, N11, N13 all cite text the fold wrote or left stale). Above the "roughly half" threshold §2 names as the point where the folds themselves are the defect source. |
| **Checklist item count** | 26 → 30. Grew by four, all in phases 1–3 and all tied to a settled decision. Stabilizing, not designing-under-review. |
| **Premise failures** | One, and it runs backwards: round 1's F6 asserted `DEFERRED.md:503` "already decided" `EnginePrivateLocation`'s home. It did not — BCAW-M4 is a carried finding under a `Pending` entry (N5). The fold accepted that premise and built D6 on top of it. §2's between-rounds step 1 exists precisely to catch this and did not fire. |

**Recommendation: one more round, and a narrow one.** The plan's thesis is in better shape than the finding count suggests — the structural invariant held under exhaustive measurement in round 1 and D8 held under exhaustive measurement here, and the spike settled the one thing that needed a kernel to answer. Eight of this round's thirteen findings are text defects with one-sentence fixes (N3, N4, N9, N10, N11, N12, N13, and half of N8).

The three that need a decision rather than an edit are N1 (state the 83-site rename and give it a checklist item), N5/N6 together (`EnginePrivateLocation` is being moved on a misread record and against D7's own rule — either the rule bends with a stated reason, or the type stays, or it lands in its own module and discharges BCAW-M4), and N2 (answer Q2–Q4 or stop claiming they are answered). All three are answerable from the tree plus one owner ruling; none needs a second spike.

The thing to watch in round 3 is the second-order share. If it stays above half, the useful question is not "what else is wrong with the plan" but whether D6 should have been folded in at all — it is the single decision that produced N1, N4, N5, N6 and N11, it was taken between rounds without a review, and the plan would be smaller, more mechanical and more obviously correct without it.
