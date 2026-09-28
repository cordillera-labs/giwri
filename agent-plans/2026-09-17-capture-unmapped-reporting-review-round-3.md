# Plan review round 3 — `agent-plans/2026-09-17-capture-unmapped-reporting.md`

**Plan:** `agent-plans/2026-09-17-capture-unmapped-reporting.md` ("unmapped paths are reported, and may refuse admission")
**Snapshot:** `14dc8e4` ("docs(plan): the parent's surface and algorithm sections follow the parse-time refusal"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. The branch is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`.
**Round:** 3. The fold under review is split across two commits: `211355d` ("docs(plan): fold slice 2 round 2"), whose `git add -A` swept most of the slice-3 fold and the new slice-4 file in with a concurrent agent's work, and `2ea9e0e` ("docs(plan): fold slice 3 round 2 — giwri status becomes slice 4"), which carries the remainder. `14dc8e4` (the parent's surface and algorithm sections) is read as context. The owner answered Q3 yes: `giwri status` is cut into `agent-plans/2026-09-17-capture-status-command.md` (slice 4), and slice 3 keeps `classify_root` and the two-sink factoring.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — all 22 prior findings and all three questions resolved; 7 new findings (2 blocking, 3 major, 2 minor). **Two blocking findings exist**, and both land in the same place the last two rounds' blockers landed: the plumbing of the classification between the generic core and the crate's entries. Freeze-and-execute is **not** warranted.

The fold is good work. Every one of the nine round-2 findings closed on its own terms, the cut was executed cleanly in both directions, and I could not disprove a single claim either plan makes about `main` — including the two the fold leaned hardest on (`preserve_root_at` is the entry `capture_at` uses; `capture_within_at` uses a different one). What did not survive is, for the third round running, the classification's plumbing: this round's blockers are that the new entry's signature cannot hold (`-> Classification` over a walk whose four refusal families are all still reachable) and that the one member of the shared accumulator the round-1 fold added — matched grant entries — needs knowledge of the grant that the round-2 fold's "the `Boundary` trait keeps its one method" decision has just taken away from the core. That pattern, not either finding, is what this round's assessment is about.

---

## Prior findings

**All 22 findings and all three questions are resolved.** U1–U13 were re-checked against the revised text rather than assumed to have survived the fold; U14–U22 and Q3 were re-examined against the tree as step 5 requires.

### Round 1 (U1–U13, Q1–Q2) — all still resolved

- **U1** — **resolved, and still resolved after the narrowing.** The decision survives the round-2 fold intact (bullet 4): an unlistable *unmapped* directory is one `capture_unmapped` warning with no descent, pinned at the unmapped position by item 37 and guarded at the included position by item 39. The guard is still behaviourally correct on arrival — an unreadable directory at an included position refuses through `host.descend(entry_name).map_err(unreadable(at))?` (`capture_walk.rs:706`). One new precision defect sits *inside* the rule (U27) and is filed separately, not as a reopening.
- **U2** — **resolved.** Phase 1's first block is still `giwri-engine`'s, over a synthetic directory tree (item 33), and bullet 3's reason — `disposition(capture, node, reserved)` is per-node and the definition layer has no listing, ordering or node kinds — still matches the tree (`sorted_names`, `:793-808`; `observe`'s `NodeState` match, `:697-740`).
- **U3** — **resolved, and strengthened by the U15 fold.** Item 45 keeps "no `CaptureRecord` body is preserved and the registry admits nothing", and bullet 20 now makes it true by construction: the decision moves to `capture_at`, so `record_observation` — which preserves the body at `capture.rs:945` and does `registry.begin()` / `transaction.admit(...)` at `:946-947` — is never entered.
- **U4** — **resolved, and the cut improved it.** Bullet 19 still narrows the claim to `execute.rs`'s pre-flight warning vector. The cut removed `cli.rs` from `Consumes` and the `Command`/dispatch/exit-code item from phase 3; `execute.rs` remains in `Consumes` as context for the pre-flight claim only, and no phase-3 item edits it, which is consistent.
- **U5** — **resolved.** `LocalConfigSearch::of_this_process` plus a by-hand constructor (bullet 23, item 69), on the shape `HelperSearch::of_this_process` (`installation.rs:446-452`) and `NixEnvironment::of_this_process` (`hermetic_store_tooling.rs:669-676`) already use.
- **U6** — **resolved.** Codes in `error_code.rs`, construction in `capture_warning_report.rs` with its doc widened (bullet 19, item 71).
- **U7** — **resolved.** `still_anchored` keeps a `CaptureFailure`-taking helper the widened `capture_failure` delegates to (bullet 21, item 74); the fourth caller (`publish_command.rs:479`) is still counted in items 45 and 66.
- **U8** — **resolved as to the parameter**, which is gone; `ReservedNamePolicy::FirstSegment` is stated and exists (`capture_walk.rs:368-374`). The mechanism the round-2 fold chose in its place raises U23, U24 and U29.
- **U9** — **resolved.** Bullet 22 and item 72 give `admit_graph_instance` the policy and the `&mut Vec<MachineWarning>`; its one caller is still `run_observed` (`awaken_command.rs:1779`), whose own parameter that vector is (`:1671`).
- **U10** — **resolved.** Item 82 says `Pending`.
- **U11** — **resolved.** Effect in `boundary-summon-semantics.md` (item 79), location/search order/override in `packaging-and-host-integration.md` (item 80), cross-referenced.
- **U12** — **resolved.** Four items now carry `(guard)` (39, 40, 47, 54) and each asserts over a surface that exists today: `CaptureError` variants and a succeeding walk; the `Skip`/`continue` prune ahead of `descend`; `PASSED_VARIABLES` (`hermetic_store_tooling.rs:646`); `every_capture_failure_kind_maps_to_a_stable_exec_error_kind`.
- **U13** — **resolved.** Bullet 24 covers both entry families by name. Where the bookkeeping it describes now lives is U24.
- **Q1** — **answered**, in three places (bullet 15, item 52's message, item 79's document).
- **Q2** — **answered**; the premise still holds — `capture`'s callers are `instance_recovery.rs` ×2, `publish.rs` ×1 and `publish_command.rs:479`, all in test modules.

### Round 2 (U14–U22, Q3)

- **U14** (blocking) — **resolved.** The fold widened `preserve_root_at` alone and stated the asymmetry out loud ("true of five and false of one", bullet 18; item 59). Every premise of the fix holds on the tree:
  - `preserve_root_at` *is* the entry the admission Capture uses — `capture.rs:764` — and `record_observation` at `:770` is the only constructor of `CaptureOutcome` (`:950-955`), so `host_warnings()` can be populated nowhere else.
  - It can drive the core **without the two subtree entries changing**: `preserve_subtree_at` reaches the core directly, calling `preserve_directory` (`:598`) for a directory source and `observe` (`:684`) for a file source, so it constructs and discards its own accumulator with no signature change.
  - "which keeps its own return and its own callers" is exact for `preserve_anchored_at`: besides `preserve_anchored`, it has one real production caller, `publish_mutation.rs:656`. Removing the `preserve_root_at → preserve_anchored_at` delegation (`capture_walk.rs:440-446`) orphans nothing.
  - The widening is cheaper than the fold claims: `lib.rs:350-353` exports `preserve_anchored`, `preserve_root`, `preserve_subtree` and `preserve_subtree_at` only — `preserve_root_at` and `preserve_anchored_at` are not re-exported, so no published signature moves at all.
- **U15** (blocking) — **resolved as to the decision frame.** Bullet 20 puts the decision in `capture_at` on the returned classification, before `record_observation` is entered; `record_observation` takes the `Classification` as a parameter and keeps `-> Result<CaptureOutcome, CaptureFailure>` (`capture.rs:919-938`), so `capture_within_at` (`:898`) still cannot be handed a refusal. The type split is intact. The sentence the fold wrote about the Summon path's own classification is wrong on its face — U25.
- **U16** and **U17** (major) — **resolved.** The absorption is narrowed to the listing alone and the three name-level refusals keep today's behaviour at every position, with the consequence descent creates stated rather than hidden (bullet 17). The reason given is exact against the tree: `sorted_names`' `UnnameableBytes` arm (`:796-800`), `TreeEntry::check_name` (`:611`) and `CapturePattern::new` (`:622-628`) all run before `boundary.participation(&pattern)` (`:638`), so the refused entry genuinely has no disposition. `sorted_names` is therefore taken unchanged, as `Consumes` claims, and no phase-2 item touches it. **The new non-UTF-8 pin is in the right crate:** item 38 sits under phase 1's `giwri-engine` heading (line 32), which is where `CaptureError`, `sorted_names` and the descended position are all visible. Where the rule's *one* absorbed refusal actually lives is U27.
- **U18** (major) — **resolved as stated.** `classify_root(root, boundary: CaptureBoundary)` takes the concrete grant-side type, the `Boundary` trait keeps its one method (`capture_walk.rs:237-240`), and the asymmetry is stated: the reserved marking is applied by `classify_root` over the report the core produced, outside the shared report, "because nothing on the admission path reports reserved paths" (bullet 18, item 60). **Who applies it, now that status is slice 4:** `classify_root` itself, in `giwri-engine`; slice 4's `classify_project_at` wraps it and the CLI never sees `ReservedPaths`, which is consistent with the parent's slice-4 row ("the engine builds the boundary it classifies under"). The decision is coherent. Three of this round's findings are its consequences (U23, U24, U29).
- **U19** (minor) — **resolved.** The hermetic guard is now item 47, under the `giwri-engine` heading, where `PASSED_VARIABLES` (a private `const` in a module `lib.rs:248` declares without `pub`) and `pub(crate) NixEnvironment` are visible.
- **U20** (minor) — **resolved.** Item 41 no longer carries `(guard)`; the four remaining marks are all correct (see U12 above).
- **U21** and **U22** (minor) — **resolved by the split**, and by slice 4 rather than by omission. Slice 4's Design answers both: the engine gains `classify_project_at(anchor, at, &ProjectConfig)`, which derives `ReservedPaths` and builds the boundary itself so the CLI learns nothing about the set (U21), and the command resolves through `resolve_anchored_project` and hands the anchor down (U22). Both are load-bearing in slice 4's checklist (its phase-2 item and its "resolved and held once" phase-1 item). Neither is a defect in slice 3 any more: nothing here builds a boundary outside `capture_at`/`capture_within_at`, and nothing here resolves a project root. The seam the two plans now meet at is U26.
- **Q3** — **answered yes by the owner**, and the cut is executed correctly in both directions. Slice 4 exists with its own `Consumes`, checklist, validation step and `Review history` naming the parent round that produced it; slice 3's `Unblocks` names it; its `Does not implement` hands it the command, the `Command` variant, the dispatch arm and the rendering; the parent's Slices table has four rows and the fourth carries the command. The justification the answer rested on is kept: item 34's equivalence over a populated root is still there, and it is what makes the collecting sink pay for itself inside this slice.

**Cross-slice check on `exclude_covers_reserved`.** Slice 2's round-2 fold made a reserved-covering `exclude` a **parse-time** located refusal (`exclude_covers_reserved`), retiring it as a warning and leaving `validate_refinement` untouched. Slice 3 is clean against that in both directions: `grep -n "exclude_covers_reserved\|reserved"` over the slice returns only the reserved *marking*, `classify_root` reading the set back out of the boundary, and `ReservedNamePolicy::FirstSegment` — no warning, and nothing anywhere that relies on the relation "ignoring" or "voiding" an exclude. Bullet 24's two named authored warnings, `include_entirely_excluded` and `exclude_covered_by_exclude`, are exactly slice 2's surviving pair. The decision-2/5/8 changes reach slice 3 only through decisions 2, 3 and 4, which `Consumes` cites and which did not move.

---

## New findings

### U23 — `classify_root(…) -> Classification` cannot hold: every refusal family the core raises is still reachable from a store-free walk — **blocking**

Bullet 18 and item 60 both fix the signature as `classify_root(root, boundary: CaptureBoundary) -> Classification`, with no `Result`. Slice 4 repeats it (`classify_project_at(anchor, at, &ProjectConfig) -> Classification`). The collecting sink removes the *store* failures and nothing else. Everything the core can refuse with is independent of the sink:

```rust
// crates/giwri-engine/src/capture_walk.rs
for name in sorted_names(host, at)? {            // :795  Unreadable, :796-800 UnnameableBytes
    TreeEntry::check_name(&name).map_err(unnameable(&child))?;   // :611  Unnameable
    let pattern = match CapturePattern::new(&relative) { … }     // :622-628 Unlocatable
    let node = host.inspect(entry_name).map_err(unreadable(at))?;    // :695  Unreadable
    let held = host.descend(entry_name).map_err(unreadable(at))?;    // :706  Unreadable
    NodeState::Other | NodeState::Absent => Err(CaptureError::Unrepresentable { … })  // :741-743
```

`classify_root` also opens the root itself, which is the `Directory::open(root).map_err(unreadable(root))?` refusal `preserve_anchored` carries (`:397`). And the slice *requires* these to stay reachable: item 38 pins that an illegal name inside a descended unmapped directory "still refuses with its existing variant", and item 39 guards the included position. An infallible entry over a fallible walk is not a shape the executor can write; the first `?` in the core stops it.

This is not only a return-type edit. It decides a behaviour neither plan states: what the classification does when the walk meets an unreadable *included* directory — which is a refusal on the admission path, and which a read-only report has no obvious answer for. Slice 4's error-path item covers only resolution refusals (an uninitialized root, a pre-`0.5.0` project) and its exit-code paragraph covers only `refuse`-with-unmapped; a `CaptureError` out of the classifier lands in neither.

**Recommendation: fix.** `classify_root(root, boundary: CaptureBoundary) -> Result<Classification, CaptureError>`, stated in bullet 18 and item 60, with one sentence saying that the collecting sink removes the store's refusals and no others, and that a host refusal from the classifier reaches the operator as the ordinary located error — which also tells slice 4 what its command does with one. The alternative — an infallible entry that carries refusals *inside* `Classification` as a fourth member — is a wider design (it changes what "the same answers as `preserve_root` acts on", item 34, even means) and I would reject it inside a reporting slice.

### U24 — the matched-entry complement needs the grant's entries, which a `B: Boundary` core can no longer see — **blocking**

Two frozen statements cannot both hold, in the same shape as U14:

- Bullet 24 (the round-1 fold) and item 59 put matched-entry bookkeeping **inside the shared accumulator**: "the sink accumulates the set of grant entries a visited node was *equal* to and `Classification` reports the complement"; "the report accumulator (shallowest-node, nested excludes, matched entries) shared by both sinks".
- Bullet 18 (the round-2 fold) freezes the other end: the core stays generic, "the `Boundary` trait keeps its one method", and neither `RefinedBoundary` nor `WholeRoot` is asked for anything it does not own.

`Boundary` answers one question about one node (`capture_walk.rs:237-240`) and cannot enumerate `capture.include`/`capture.exclude`. A complement is over a set the core has no way to obtain: it cannot ask the boundary for the entries, and the five entries that construct the accumulator are themselves generic over `B` — `preserve_root(store, root, boundary: B)` is called with `WholeRoot` from `slot_observation.rs:462` and `publish.rs:2895` after slice 2, and `preserve_root_at` is generic too, so even the admission entry, whose caller passes a concrete `CaptureBoundary` (`capture.rs:767`), cannot seed the list without being specialized.

There are exactly two coherent resolutions and the plan states neither:

- the accumulator records the *visited* nodes' equality hits only, and the complement is computed **outside** the shared report by the two concrete sites (`capture_at` and `classify_root`), which contradicts bullet 24's stated home for the bookkeeping and puts one computation in two places — the drift the shared report exists to prevent; or
- the entries that must report unmatched patterns take the concrete `CaptureBoundary` rather than `B: Boundary`, which is the same argument U18 already accepted for `classify_root` and would extend it to `preserve_root_at` — whose only caller already passes one, and which the plan has already singled out as the exception.

**Recommendation: fix**, by the second option, and say it in bullet 18 beside the existing exception: `preserve_root_at` takes `CaptureBoundary` as well as returning the `Classification`, so the two entries that produce a reportable classification are the two that hold the grant, and the generic core keeps a one-method trait and carries no member it cannot compute. That also makes the reserved marking (U18's "one asymmetry") and the unmatched complement one story rather than two exceptions with different reasons. The first option is defensible if the owner prefers to keep every `preserve_*` generic, but then bullet 24 has to stop saying the shared accumulator carries matched entries.

### U25 — "the empty classification a `RefinedBoundary` walk produces by construction" is wrong about both halves — **major**

Bullet 20's closing sentence: "`capture_within_at` hands it the empty classification a `RefinedBoundary` walk produces by construction." Neither clause survives the tree.

- **The walk does not produce it.** `capture_within_at` walks through `preserve_subtree_at` (`capture.rs:890`), not `preserve_root_at`, and item 59 has the five kept entries "construct the accumulator and discard it". So the value `capture_within_at` passes to `record_observation` cannot be the one the walk produced; it has to be a separately constructed empty `Classification`, which no item names (there is no `Classification::empty()` anywhere in the plan).
- **It would not be empty.** Only the unmapped member is empty by construction under a `RefinedBoundary` (either side's `Skip`/`Excluded` wins in `conjoin`, `:334-341`). The included-roots member is precisely the selected subtree, and the matched-entry complement over the *grant* would name every grant entry outside the selection — i.e. a Summon that followed this sentence literally would emit a `capture_pattern_unmatched` warning for most of the project's `include` list. Round 2 verified the bookkeeping "still runs, which is inert rather than wrong"; it is inert only because it is thrown away, which is the fact the sentence obscures.

Item 43 pins only the unmapped half of the Summon's behaviour ("yields **no** unmapped warnings"), so the checklist does not catch this either.

**Recommendation: fix** — two clauses. Say that the subtree entries discard their accumulator like the other four and that `capture_within_at` constructs an empty `Classification` (naming the constructor), and say *why* the walk's own is discarded rather than passed: a classification of a selection is not a thing (bullet 18 already argues exactly this for `classify_root`), so its unmatched complement would be a false statement about the grant. Then extend item 43 with "and no `capture_pattern_unmatched` warning", which is the assertion that makes the discard observable.

### U26 — `classify_root` takes a pathname, and slice 4's `classify_project_at` is an anchored entry over it — **major**

Slice 4's Design makes the anchored resolution one of its three settled decisions: "The root is resolved once, and held… which is why the engine entry is the `_at` spelling, matching `preserve_anchored_at`, `preserve_root_at` and `preserve_subtree_at`", against `resolve_project`, which "discards the descriptor and returns a pathname the classifier would resolve a second time". Its phase-2 item creates `classify_project_at(anchor, at, &ProjectConfig) -> Classification`, which "derives `ReservedPaths`…, constructs the grant-side `CaptureBoundary` with it, and calls `classify_root`".

But slice 3 gives it only `classify_root(root, boundary)` — the unanchored spelling, which opens the root by pathname the way `preserve_anchored` does (`capture_walk.rs:397`). An `_at` wrapper over a pathname-resolving callee re-resolves inside the engine, one frame below the seam slice 4's whole paragraph exists to close: the anchor is held, and then a pathname is opened again anyway. The `_at` property stops one frame short of where slice 4 says it reaches.

This is the split's own seam. Slice 3 answers "who creates `classify_project_at`" correctly — slice 4 does, in `giwri-engine` — but the anchored *classifier* it must call exists in neither plan's items.

**Recommendation: fix**, in slice 3, by the same pairing the walk family already uses: `classify_root_at(anchor, at, boundary) -> Result<Classification, CaptureError>` with `classify_root` as the one-line pathname spelling above it, exactly as `preserve_anchored`/`preserve_anchored_at` stand today. It costs one line and one item here and makes slice 4's stated decision true. The alternative — leaving the re-resolution and saying it is acceptable because nothing durable follows — is available to the owner, but slice 4 has already argued against it in its own words, so the two plans would then disagree.

### U27 — the one absorbed refusal is named "the listing", and the refusal the plan's own test produces is the `openat` — **minor**

Bullet 17 says, in bold, "**Exactly one refusal is absorbed, and it is the listing:** an unmapped directory that cannot be listed is a leaf". Two sentences earlier the same bullet names the mechanism correctly — "opening one can fail (`openat(O_DIRECTORY)` refuses an unreadable directory)". Those are two different sites:

- the `openat` is `host.descend(entry_name).map_err(unreadable(at))?` in `observe` (`capture_walk.rs:706`), and it is what the phase-1 probe (item 37, an unlistable unmapped directory) and the `(guard)` (item 39, the same at an included position) actually exercise — a mode-`000` directory fails `DESCEND` = `O_RDONLY|O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC` (`anchored_walk.rs:101-104`);
- the *listing* is `host.entry_names()` inside `sorted_names` (`:795`), which runs one frame lower, in `preserve_directory`, after the descend succeeded. It can still fail — `entry_names` dups the held descriptor (`anchored_walk.rs:1133-1140`), so it needs no search permission, but `EIO`, `EMFILE` on the `try_clone`, and a filesystem-level error all reach it.

Under the rule as written ("cannot be listed"), that second failure at an unmapped directory must also be absorbed into the node's single warning. It is implementable **without touching `sorted_names`** — the absorption is at the caller, not in the helper — but only if the core knows the disposition of the directory it is currently listing, and `preserve_directory` does not receive it today (it takes `prefix`, `boundary`, `policy`) and no phase-2 item gives it one. Follow the bold sentence instead and absorb only at `descend`, and a directory that opens but cannot be read refuses admission, contradicting the rule two lines above it.

**Recommendation: fix**, cheaply — say "the open-or-listing of an unmapped directory", name both sites, and add to item 61 or 62 that the core carries the current directory's own disposition so the absorption has one home. This keeps `sorted_names` unchanged, which is what U17's fold bought and what `Consumes` still claims.

### U28 — after the threading, `capture_at` holds the `unmapped` policy twice — **minor**

Bullet 14 has `capture`/`capture_at` take "an already-resolved `UnmappedPolicy` value", resolved by the CLI as the OR of two scopes, so "nothing below the CLI knows a configuration file exists". But slice 2 parses the key onto `Capture::unmapped` inside `ProjectConfig`, and `capture_at`'s existing signature already carries `config: &ProjectConfig` (`capture.rs:764-778` reads `config.capture` for the boundary). So from the fold onward the engine holds two answers to one question — the resolved parameter and `config.capture.unmapped` — and nothing says which is authoritative or that the field is never read below the CLI.

They cannot contradict (OR only escalates), so this is an unstated invariant rather than a bug. It is the shape `CLAUDE.md` asks to be stated once rather than left to be equivalent by accident, and slice 2's own pin (re-run here as item 90) means a future reader will be looking at both.

**Recommendation: fix** — one clause in bullet 14: the parameter is the effective policy and `config.capture.unmapped` is the project scope's *input* to it, never read inside `giwri-engine`. A phase-1 assertion that a `refuse` in `giwri.toml` alone still refuses through the parameter would make it observable, but the sentence is the part that matters.

### U29 — the reserved-marking member has no assertion in this slice and no consumer until slice 4, against a 100%-coverage gate — **major**

Item 60 has `classify_root` "applying the reserved marking outside the shared report", and bullet 18 states it is "the one report member the storing sink does not carry". Nothing in slice 3 reads it: item 33's cases are included / excluded / unmapped / traversal-ancestor, the shallowest-node rule, nested excludes, engine-reserved names, an unmapped symlink, a nested `giwri.toml`, and ordering — no reserved path is marked or asserted anywhere in phase 1, and slice 4 owns every test that prints one.

That is not merely a thin test. `Classification` is `pub` in `giwri-engine`, so its reserved-marking accessor is a public function with no caller and no test in the tree slice 3 leaves behind, and item 87's gate is "100% function coverage, zero uncovered lines in the LCOV export". A hand-written accessor nothing calls is counted and uncovered (unlike an unused derive, which is elided), so slice 3's own validation step fails on a member it added for a slice that has not landed.

**Recommendation: fix** — extend item 33 with the marking: a project-reserved path (`giwri.toml`, and a `[ritual.<alias>].path`) is `Included` and marked reserved, an ordinary include is not, and a *nested* `giwri.toml` is neither (which the item already half-covers by calling it unmapped). That is one clause, it is the assertion slice 4's report will rely on, and it makes the member pay for itself where it is built. Deferring the member to slice 4 is the alternative — but then `classify_root` stops reading the reserved set out of the boundary and U8's fold has to be reopened, which is the more expensive answer.

---

## Questions

None. Every concern this round is grounded in a citation from the snapshot; nothing here turns on an unmeasured premise or on a maintainer preference I could not decide from the tree.

---

## What was verified and held

All on `14dc8e4`, which is `main` at `1866f7e` plus plan documents.

- **U14's fix is exactly right and slightly cheaper than claimed.** `preserve_root_at` is `capture_at`'s entry (`capture.rs:764`); `preserve_subtree_at` is `capture_within_at`'s (`:890`), so the two subtree entries are untouched by the widening; `preserve_anchored_at` keeps a real production caller in `publish_mutation.rs:656`; and neither `preserve_root_at` nor `preserve_anchored_at` is re-exported from `lib.rs:350-353`, so no published signature moves.
- **The type split is intact after the U15 fold.** `record_observation`'s error type is untouched (`capture.rs:919-938`), it is still the one function both families share, and the refusal now lives one frame above it, so `capture_within*` cannot reach `UnmappedRefused`.
- **The refusal message's scope naming is consistent with the engine knowing nothing.** `AdmissionCaptureFailure::UnmappedRefused { roots }` carries roots only; the CLI, which resolved the OR, is the frame that can name which scope demanded it, and item 52 places the assertion there.
- **`sorted_names` really is taken unchanged.** No phase-2 item touches it, and the three name-level refusals keep today's behaviour at every position, which is what U16/U17's narrowing promised.
- **The `(guard)` convention is applied correctly**, at four items, each over a surface that exists today.
- **Item 34's equivalence is still the collecting sink's justification** and survives the cut, which is what Q3's answer rested on.
- **The cut is complete in both directions.** No item, bullet or `Consumes` entry in slice 3 mentions the `Command` variant, the dispatch arm, the exit code or the rendering; slice 4 carries all four plus the engine wrapper, and `cli.rs` left slice 3's `Consumes` with them. Slice 3's `Does not implement` and slice 4's `Consumes` name each other.
- **No overlap or gap with slice 2 after both folds**, and the parse-time refusal reaches slice 3 in neither form (see the cross-slice check above). Slice 2's `Does not implement` still names `HostWarning`, `AdmissionCaptureFailure`, `classify_root`, `giwri status` and the machine-local file; all five are in slice 3's or slice 4's checklist.
- **No retired vocabulary.** `grep -n "Participation\|Skip"` over slices 3 and 4 above their histories returns nothing: slice 1 retires `Participation` for `NodeDisposition`, and both plans are written in the surviving vocabulary.
- **Layout (step 10).** `## Review history` is last; everything above it is finding-free in both plans — no finding id, round number, probe label, record path or pointer into the history. The `**Date:**` line's "(revised the same day after rounds 1 and 2)" is document metadata of the form the converged sibling slice carries, and points at no record. Slice 4's `Review history` is a proper cut record: which parent round produced the seam, which findings came with it, and where each was settled.
- **The Round 2 history entry is accurate.** 9 findings in the stated 2/3/4 mix, one question, all thirteen round-1 findings and both questions confirmed resolved, no premise failure in either direction, and the item count: **45**, as stated, down from 47.
- **Every option-enumeration requirement is met.** Each of the nine round-2 entries names the rejected alternatives and the reason the chosen one fits, and the U21/U22 entries say plainly why the split resolves them rather than deferring them.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 2 → 2 → 2. Flat for three rounds, and this time the flatness is not cosmetic: all six blockers are in one region. Round 1's were that the classification had no crate and no body; round 2's were that it had no channel out of the walk and the wrong consumer; round 3's are that its entry cannot return what the plan says and that its one shared member cannot be computed where the plan puts it. Each fix was correct and each exposed the next joint of the same pipe. |
| **New findings per round, all severities** | 13 → 9 → 7, over a plan that went 39 → 47 → 45 items. Falling, and the mix is holding (2/3/8 → 2/3/4 → 2/3/2). |
| **Second-order share** | 6 of 7 cite text the round-2 fold (or the cut) introduced — 86%, essentially unchanged from round 2's 89% and well above the "the folds themselves are the defect source" threshold. Only U28 cites round-1 text. The context that excused round 2's number is weaker this time: `2ea9e0e` was a *narrowing* fold, not a rewrite, so the new findings are not an artifact of most of the Design being new. |
| **Checklist item count** | 45 here, but **67 across the two plans** (45 + slice 4's 22), up from 47 before the cut. The split moved roughly six items and then specified the command properly, which is what a split is for; the honest reading is that slice 3's own count stabilized and the family's grew. Slice 3 is now defensibly sized for execution. |
| **Premise failures** | None, in either direction, for the third round running. Every claim I re-checked held exactly: `capture.rs:764/770/890/898/919/945-947`, `capture_walk.rs:237-240/368-374/399/598/611/622-628/684/706/793-800`, `anchored_walk.rs:101-104/1133`, `publish_mutation.rs:656`, `lib.rs:350-353`, `awaken_command.rs:1779`, the four test callers of `capture`. The fold's own re-verification record agrees with mine in every case. |
| **Findings per decision** | **"The classification is a second sink over the same generic core" now carries ten findings across three rounds** — U2, U8, U14, U15, U18, and this round's U23, U24, U25, U26, U29. Every round has found its plumbing under-specified in a new place, and every round's fix has been locally correct. That is the signal the process names: the decision, not its implementation, is what is under review. By contrast the descent decision, which carried four at round 2, added one minor (U27) and is settling. |
| **Unmeasured premises** | None. Everything here is decidable by reading the tree; no spike is warranted. |

**Recommendation: question the decision.**

Not another round on the same shape. The two-sink factoring is *sound* — I checked it a third time and it holds — but this slice is the wrong place for the half of it that has produced ten findings. Everything that has gone wrong is about the collecting sink's **public surface**: what `classify_root` returns, which boundary type it takes, whether it is anchored, which member the shared report carries, and who tests the member it carries alone. None of that is the reporting slice 3 is named for, and all of it is what slice 4 exists to consume.

So the next fold should weigh one option it has not yet considered: **move `classify_root`, the collecting sink and the reserved marking into slice 4**, leaving slice 3 with the generic core, the descent rule, the warning family, the policy and the refusal — a slice whose classification never leaves `capture_at`. U18, U23, U26 and U29 evaporate; U24 reduces to the one concrete entry that produces warnings; the factoring gets designed once, beside its only consumer, with a command to assert it against instead of an equivalence test standing in for one. The argument against is the one Q3 already weighed — the collecting sink is what makes the report assertable without a store, and that is a property of the reporting — and it is real. This is a maintainer call, and the evidence for it is now two rounds better than it was when Q3 was asked.

If the decision stands as it is, the minimum before execution is **U23 and U24**: the first is a signature the compiler refuses on the first `?`, the second is a member the executor cannot compute where the plan puts it, and both are answered by the same sentence — the entries that produce a reportable classification take the concrete grant-side boundary and return a `Result`. U25 and U26 should travel with them, since all four are about what the classification's producers and consumers are actually handed.

**Freeze and execute is not warranted.** Two blocking findings stand, and the plan's central mechanism has not yet survived a round.
