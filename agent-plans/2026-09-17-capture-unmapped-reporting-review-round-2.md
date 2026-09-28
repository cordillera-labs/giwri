# Plan review round 2 — `agent-plans/2026-09-17-capture-unmapped-reporting.md`

**Plan:** `agent-plans/2026-09-17-capture-unmapped-reporting.md` ("unmapped paths are reported, and may refuse admission")
**Snapshot:** `f00f51b` ("docs(plan): fold slice 2 round 1"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. `f00f51b` is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`.
**Round:** 2. The fold under review is `ff7fcbd` ("docs(plan): fold slice 3 round 1"), which rewrote most of the Design and took the checklist from 39 items to 47. The sibling fold `f00f51b` landed after it and is read as context: it supplies `CaptureBoundary::reserved()`, which this slice's `Consumes` line now depends on, and it corrects the parent's decision 8 to "an entry that *is* a reserved path, not an ancestor".
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "One round", "Between rounds", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — all 13 round-1 findings and both questions resolved; 9 new findings (2 blocking, 3 major, 4 minor) and 1 question. **Two blocking findings exist**, both inside the one paragraph round 1 asked the fold to write.

The fold did the organizing thing round 1's closing note asked for: it named `Classification`, gave it a crate, a body and a stated question, and re-placed the phase-1 tests by what each crate can observe. Every one of the thirteen findings closed, and I could not disprove a single claim the fold makes about `main`. What the new paragraph does not survive is the plumbing: the type it names has to travel from the walk to `record_observation`, and the plan simultaneously freezes both ends of that path — `preserve_*` "keep their signatures", and `record_observation` is handed a `ContentDigest`. That is U14, and U15 is its twin: the function the fold makes the classification's consumer is the one function the admission path and the explicit-Summon path share, which is exactly the seam the type split exists to keep apart.

---

## Prior findings

All thirteen round-1 findings and both questions are **resolved**. Each was re-checked against the tree, not merely against the fold's prose.

- **U1** (blocking) — **resolved.** Option (b) is recorded as a decision with its rejected alternatives (Design bullet 4; `Review history` U1), pinned at the unmapped position by phase-1 item 38 and mirrored by a `(guard)` at the included position (item 39). The guard is behaviourally correct on arrival: an unreadable directory at an included position refuses through `observe`'s `host.descend(...).map_err(unreadable(at))?` (`capture_walk.rs:706`), and the three name-level refusals stand at `:611`, `:622-628` and `sorted_names`' `UnnameableBytes` arm (`:797-800`). The chosen rule is sound; two new defects sit inside it (U16, U17) and are filed separately rather than as a reopening, because the decision U1 demanded is present and reasoned.
- **U2** (blocking) — **resolved.** The `giwri-definition` heading is gone from phase 1 entirely; the bullet is now `giwri-engine`'s first item, over "a synthetic directory tree" (item 34), and Design bullet 3 says why the definition layer cannot hold it. The reasoning matches the tree: `disposition` is per-node, and kind, order and listing are all the walk's (`sorted_names`, `:793-808`; `observe`'s `NodeState` match, `:697-740`). The same defect recurs once in the fold, for a different test — U19.
- **U3** (major) — **resolved.** Item 45 now reads "no `CaptureRecord` body is preserved and the registry admits nothing", and both halves name real steps: `capture.rs:945` preserves the body, `:946-947` is `registry.begin()` then `transaction.admit(...)`. The order the Design asserts is exact — `preserve_root_at` at `capture.rs:764`, `record_observation` at `:770` — so "objects but no fact" is the true claim, and Design bullet 2 states the CAS consequence Q1 asked for.
- **U4** (major) — **resolved.** The sentence is narrowed to `execute.rs`'s pre-flight warning vector (bullet 6), `execute.rs` and `cli.rs` are in `Consumes`, and item 76 names the `Command::Status` variant, the `dispatch_status` arm and its own exit-code decision. Consistent with the callers: the top-level match at `execute.rs:145-183` is exhaustive over `Command` and every non-document arm returns its own `dispatch_*` (`Command::Capture => return dispatch_capture(...)`, `:157`).
- **U5** (major) — **resolved** as to shape. Both models exist as the fold describes: `HelperSearch::of_this_process` (`installation.rs:446-452`) beside the by-hand `new` (`:431-441`), with the `unsafe`/`set_var` argument stated in its own doc at `:411-419`; `NixEnvironment::of_this_process` (`hermetic_store_tooling.rs:669-676`) beside `passing` (`:663`). The restated guard witnesses what it claims — `PASSED_VARIABLES` is `["HOME", "NIX_SSL_CERT_FILE"]` (`:646`) and the environment is composed, not inherited (`NixEnvironment::state` calls `command.env_clear()`, `:681`), so an allowlist assertion plus an ambient-variable exclusion does cover every future variable, `GIWRI_CONFIG` included. Where the guard is *filed* is U19.
- **U6** (minor) — **resolved.** Codes stay in `error_code.rs`; construction moves to `capture_warning_report.rs` with its doc widened to both families (bullet 6, item 72).
- **U7** (minor) — **resolved.** `still_anchored` keeps a `CaptureFailure`-taking helper that the widened `capture_failure` delegates to (bullet 8, item 75), leaving the displaced-root path byte-identical; the fourth caller is counted — `publish_command.rs:479` calls `capture(` inside its test module — and items 45/66 say "four".
- **U8** (minor) — **resolved.** The `reserved` parameter is dropped, `ReservedNamePolicy::FirstSegment` is stated and exists (`capture_walk.rs:373`, `reserved_name_policy.rs:30`), and the slice-2 dependency was delivered by `f00f51b`: `CaptureBoundary::reserved()` is in slice 2's phase 3 and pinned by its phase-1 item 36. How a generic core reaches that accessor is U18.
- **U9** (minor) — **resolved.** Bullet 9 and item 73 give `admit_graph_instance` the policy and the warning vector. Consistent with the callers: it has exactly one, `run_observed`'s `admit_graph_instance(anchored, &config, content.as_ref(), &registry)?` at `awaken_command.rs:1779`, and `warnings: &mut Vec<MachineWarning>` is that function's own parameter (`:1671`), seeded at `:1701`.
- **U10** (minor) — **resolved.** Item 85 says `Pending`.
- **U11** (minor) — **resolved.** Effect in `boundary-summon-semantics.md` (item 82), location/search order/override in `packaging-and-host-integration.md` (item 83), cross-referenced both ways.
- **U12** (minor) — **resolved.** The `(guard)` marker and its heading sentence are adopted (line 29) and five items carry it; "(red)" is dropped from the phase heading. One of the five cannot pass on arrival — U20.
- **U13** (minor) — **resolved.** Bullet 12 covers both entry families by name and states that the sink accumulates the matched-entry set.
- **Q1** — **answered**, and the answer is carried in three places (bullet 2, item 52's refusal message, item 82's document).
- **Q2** — **answered**: `capture` takes the parameter and the widened return, with the asymmetry argument stated. The premise still holds — `capture`'s only callers are `instance_recovery.rs` ×2, `publish.rs` ×1 and `publish_command.rs:479`, all in test modules.

**Decision-8 check.** The fold does not restate the corrected reserved-path exception anywhere, in either form: `grep -n "decision 8\|ancestor\|reserved"` over the slice returns only the reserved-*marking* in the status report, `classify_root` reading the reserved set back from the boundary, the shallowest-node/ancestor-of-an-include wording, and the parent-decision citations in `Consumes` (decisions 2, 3, 4 — not 8). There is nothing here for a reader to recover the dropped ancestor half from.

---

## New findings

### U14 — the `Classification` has no way to reach `record_observation` while every `preserve_*` keeps its signature — **blocking**

Design bullet 3 makes `record_observation` one of the classification's two consumers ("which reads only the unmapped and unmatched lists to build `HostWarning`s and to decide the policy"), and item 64 repeats it ("threaded by `record_observation` from the `Classification`"). Design bullet 5 and item 60 both freeze the other end: "`preserve_*` keep their signatures and drive the storing sink."

Those cannot both hold. The admission path's whole channel between the walk and the recording is a digest:

```rust
// crates/giwri-engine/src/capture.rs:764-778
let tree = preserve_root_at(
    content,
    anchored.held(),
    Path::new(""),
    CaptureBoundary::new(&config.capture),
)?;
record_observation(
    root,
    config,
    git,
    tree.digest(),
    …
```

`preserve_root_at` returns `Result<Preserved, CaptureError>` (`capture_walk.rs:434-447`), `Preserved` is a durability proof over one digest, and `record_observation` is the only constructor of `CaptureOutcome` (`capture.rs:950-955`), so it is also the only place `host_warnings()` could be populated. An accumulator threaded through the *core* is fine — `preserve_directory` can take a `&mut` report without changing what it returns — but nothing the core accumulates can leave the crate's public entries unless one of them says so.

The fix is a stated one, not an executor's choice: either `preserve_root_at`'s return widens to carry the report (and "the six `preserve_*` entries" in `Consumes` becomes five kept and one widened), or a seventh entry — `preserve_root_reporting_at`, or whatever it is called — is added beside it and named in phase 2, with the other five delegating as they do today. Both are compatible with the rest of the design; neither is compatible with the sentence as written.

**Recommendation: fix.** I would take the widened return on `preserve_root_at` alone: it is the single entry `capture_at` uses, the other three root entries are one-line delegations onto `preserve_anchored_at` (`:373`, `:398`, `:440-446`) and the two subtree entries are a different shape above the core, and a second root entry is a second place for the two sinks to drift — which is the thing bullet 3 says the shared report type exists to prevent. Adding a reporting entry is defensible if the executor would rather leave four published signatures untouched; what is not defensible is leaving the plan asserting both.

### U15 — making `record_observation` decide the policy puts the refusal on the path the type split exists to protect — **blocking**

Bullet 3 says the classification is asked its question by "`record_observation`, which reads only the unmapped and unmatched lists to build `HostWarning`s and **to decide the policy**". `record_observation` is the one function both Capture families share, and the plan's own central claim depends on that sharing being policy-free:

- It is called from `capture_at` at `capture.rs:770` (admission) and from `capture_within_at` at `:898` (the explicit Capture Summon) — deliberately, per its doc: "it is one function so that a whole-project Capture and a subtree Capture cannot drift into two record shapes" (`:912-914`).
- Its signature is `-> Result<CaptureOutcome, CaptureFailure>`. Bullet 7 requires `capture_within*` to keep returning `CaptureFailure` precisely because that type "has no such variant, so `awaken_command.rs`'s explicit-Summon catch-all cannot be handed a refusal to record as a `BoundaryFailure`". Item 43 pins the property and item 45 pins it again at the type level.

A refusal decided inside `record_observation` has to be expressible in its error type, which would give `capture_within_at` a reachable refusal variant and dissolve the type split — or it needs a second return channel and a second decision site above it, which is what bullets 1 and 7 already describe ("`capture`/`capture_at` take an already-resolved `UnmappedPolicy` value, decide inside"; "the refusal decided inside, after the walk and before any record body is preserved or admitted", item 66).

So the plan says the decision happens in two different frames. Only one of them is safe.

**Recommendation: fix** — narrow bullet 3 to what `record_observation` can do without touching its error type: it takes the classification and builds the `HostWarning`s onto the `CaptureOutcome`. The policy is decided by `capture`/`capture_at` on the report the walk returned (U14's channel), *before* `record_observation` is called at all, which also makes item 45's "no `CaptureRecord` body is preserved and the registry admits nothing" true by construction rather than by inspection — the function that preserves and admits is never entered. The alternative, threading a policy into `record_observation` and widening its error type with a variant `capture_within_at` must then prove unreachable, buys nothing and costs the slice its strongest claim.

### U16 — "at and beneath an unmapped node" is undecidable for two of the three name-level refusals it exempts — **major**

Bullet 4 absorbs two classes of refusal: an unmapped directory that cannot be listed, and "a name beneath an unmapped node that cannot be made a pattern". Item 38 widens the second class to three families — a name that "cannot be made a tree entry, is not UTF-8, or is not a legal pattern" — and item 39 guards the complement, "the same unreadable directory and the same illegal names at an **included** position still refuse exactly as today".

The name-level families have no position of their own. All three checks run *before* the boundary is consulted, in this order:

```rust
// crates/giwri-engine/src/capture_walk.rs:610-641
for name in sorted_names(host, at)? {            // :797-800  UnnameableBytes
    let child = at.join(&name);
    TreeEntry::check_name(&name)…?;              // :611      Unnameable
    …
    let pattern = match CapturePattern::new(&relative) {  // :622-628  Unlocatable
    …
    let participation = boundary.participation(&pattern); // :638
```

A name that cannot become a `CapturePattern` has no disposition, because the disposition is a function of the pattern. "At an included position" and "at an unmapped node" are therefore both undefined for exactly the entries the rule is about; the only knowable position is the **containing directory's**. Under that reading the rule is coherent and implementable, and I believe it is what the fold means — but it is not what either sentence says, and the difference is visible at the root. The root is always listed (`preserve_root_at` seeds `prefix: ""`), so an unspellable or non-UTF-8 junk entry sitting directly in the project root still refuses admission outright, even though the author never spoke for it — which contradicts the sentence the descent rule rests on, "admission keeps the property it has today, that an unreadable directory the author never spoke for does not stop `giwri awaken`". That property holds for unreadability (discovered at `descend`, after participation) and fails for unnameability (discovered before it). Slice 2 makes this reachable in ordinary use: `giwri init` omits an unspellable entry from both lists with a counted comment rather than refusing, so it writes a manifest for a root whose next admission Capture refuses on that same entry.

**Recommendation: fix** — restate both the rule and the guard over the *containing* directory's disposition ("inside a directory that is unmapped or beneath one"), and add one sentence saying what happens to an unnameable entry in the root or in an included directory: it refuses, exactly as today. Then either qualify the justification sentence to unreadability, or extend the absorption to the unmapped disposition the entry would have had — which is a second decision and a wider one, since it changes what a project root with an unspellable name does under an allowlist, and I would not take it inside a reporting slice.

### U17 — absorbing an unnameable entry beneath an unmapped node means changing `sorted_names`, which the plan consumes unchanged — **major**

`sorted_names` is a whole-listing refusal, not a per-name one:

```rust
// crates/giwri-engine/src/capture_walk.rs:793-802
for raw in host.entry_names().map_err(unreadable(at))? {
    let name = raw
        .into_string()
        .map_err(|raw| CaptureError::UnnameableBytes { path: at.join(raw) })?;
```

One non-UTF-8 name discards the entire listing. So "a name beneath an unmapped node that … is not UTF-8 … is absorbed by the ancestor's single warning" (item 38) has two implementations with different observable output:

- absorb at the call site — treat the listing failure as "unlistable", stop, one warning. Then the directory's *other* entries are never classified, and a grant entry beneath it is not reported unmatched. This contradicts the descent's own premise ("the descent exists to classify grant entries beneath unmapped nodes truthfully") for a directory that is perfectly listable apart from one odd name.
- absorb per name — skip the unnameable name and keep classifying its siblings. This is the reading item 38 spells, and it requires `sorted_names` to gain a mode, or a second listing helper beside it.

The plan chooses neither. `sorted_names` is named in `Consumes` among the surface this slice takes as given, and no phase-2 item touches it; item 63 says only that the refusals "become classification rather than refusal". Note the same fork does *not* arise for `check_name` and `CapturePattern::new`, which are already per-name and can `continue`.

**Recommendation: fix** — say per-name, and give phase 2 an item for the listing helper that carries it (a `sorted_names` that reports unnameable byte sequences to the caller rather than refusing, with the refusing spelling kept for every capturing position). This is the one place the absorption genuinely needs a second path through a shared primitive, and it is worth naming rather than discovering: a shared helper quietly given a "be lenient" flag is the shape `CLAUDE.md`'s one-canonical-implementation rule asks to be argued for.

### U18 — `reserved()` is on `CaptureBoundary`; the walk is generic over `Boundary`, which has one method — **major**

Bullet 5 drops the `reserved` parameter because "the boundary exposes the set it was built with for the report to mark reserved paths under included", and item 61 has `classify_root` "reading the reserved set back from the boundary". Slice 2 delivers the accessor on the concrete type — "`CaptureBoundary::new(&Capture, &ReservedPaths)` with a `reserved()` accessor returning the set it holds" (slice 2, phase 3) — but the walk does not see concrete types:

```rust
// crates/giwri-engine/src/capture_walk.rs:237-240
pub trait Boundary {
    fn participation(&self, pattern: &CapturePattern) -> Participation;
}
```

Three types implement it: `CaptureBoundary`, `RefinedBoundary` (`:325-332`) and, after slice 2, `WholeRoot`. Two consequences the plan does not settle:

- If the reserved marking is computed inside the shared core — which it must be if "the report half of the sink is one type both sinks own" — the core needs `reserved()` through `B: Boundary`, so the trait gains a second method. `RefinedBoundary` holds two `CaptureBoundary`s, a grant side and a selection side built with `ReservedPaths::empty()`, and would have to answer with one of them; `WholeRoot` holds none and would have to answer with an empty set it does not own. That is a trait widening in a reporting slice, and it lands on slice 2's types.
- If instead only `classify_root` reads it, `classify_root` must take a concrete `CaptureBoundary` rather than a `B: Boundary` — which is coherent, since `giwri status` never classifies under a selection (it classifies the project root under the grant), and admission's boundary is a `CaptureBoundary` too. But then the reserved marking is computed *outside* the shared report type, and the storing sink's report and the collecting sink's report differ by one member.

**Recommendation: fix** — take the second option and say it: `classify_root(root: &Path, boundary: CaptureBoundary<'_>) -> Classification`, with the reserved marking applied by `classify_root` over the report the core produced, and one sentence saying the trait is unchanged and why the storing sink does not carry that member (nothing on the admission path reports reserved paths; `giwri status` is the only consumer). Widening `Boundary` is the alternative and I would reject it: it makes `WholeRoot` and the selection side of `RefinedBoundary` answer a question they have no answer to, for a marking only one command prints.

### U19 — the hermetic allowlist guard is filed under `giwri-cli` and asserts a private `giwri-engine` constant — **minor**

Phase 1's `giwri-cli` heading is at line 48; item 50 sits under it:

> *(guard)* regression guard on the hermetic allowlist: `PASSED_VARIABLES` is exactly `["HOME", "NIX_SSL_CERT_FILE"]`, and a variable the test process genuinely carries is absent from a hermetic store-tooling child and from a Waking environment

None of that is visible from `giwri-cli`. `PASSED_VARIABLES` is a private `const` in a private module (`crates/giwri-engine/src/hermetic_store_tooling.rs:646`; `lib.rs:248` declares `mod hermetic_store_tooling;` without `pub`), `NixEnvironment` is `pub(crate)`, and both existing instances of this assertion live inside `giwri-engine`'s own test modules — `no_ambient_engine_environment_reaches_a_nix_backed_payload` (`hermetic_store_conformance.rs:1383-1420`, declared at `lib.rs:270`) and the Waking-side equivalent at `waking.rs:3145-3150`. This is round 1's U2 defect in miniature, in the item that U5's fold wrote.

**Recommendation: fix** — move the item to the `giwri-engine` block. It is a guard, so it costs nothing but its placement; leaving it where it is sends the executor to write a test in a crate whose dependency direction forbids it.

### U20 — one of the five `(guard)` items cannot compile on the tree this slice starts from — **minor**

Line 29 defines the marker: "Items marked *(guard)* pass on the tree this slice starts from and exist so a regression is named rather than discovered." Item 41 is marked and reads "a directory that is only an ancestor of an include yields no warning". The behaviour is green the moment slice 1's `Traverse` exists, which is what round 1 said — but the *assertion* is over a warning surface that does not exist yet. `CaptureOutcome` has three members and one accessor for them (`capture.rs:415-443`); `host_warnings()` is this slice's phase-2 work (item 64), and so is `Classification`. A test asserting "no host warning" does not compile until then, so item 41 is red like its unmarked neighbours.

Items 39, 40, 50 and 55 are correctly marked: each asserts over a surface that exists today (existing `CaptureError` variants, a succeeding walk, `PASSED_VARIABLES`, `every_capture_failure_kind_maps_to_a_stable_exec_error_kind` at `capture_command.rs:236`).

**Recommendation: fix** — drop the marker from item 41, or restate it as the thing that is green today ("a directory that is only an ancestor of an include is traversed and contributes no entry of its own", which `preserve_directory`'s `Traverse && !populated` prune at `:710-712` already decides) and keep the warning half unmarked. Round 1 proposed this marking, so the error is shared; it is worth correcting rather than inheriting.

### U21 — nothing says who builds `giwri status`'s boundary, which makes the CLI a third grant-side `ReservedPaths` construction site — **minor**

`classify_root(root, boundary)` takes a boundary it does not construct, so `giwri status` must build one: `CaptureBoundary::new(&config.capture, &ReservedPaths::from(&config))` after slice 2's widening. Slice 2 states a single-construction rule for that set — "`ReservedPaths` is a property of the grant, built once per Capture — at each site that builds a grant-side boundary, which is `capture_at` (admission) and `capture_within_at` (the explicit Capture Summon)" — and enumerates two sites, both in `giwri-engine`. `giwri status` is a third, in `giwri-cli`, and neither plan says so. Phase 3's item 77 says only "the `giwri status` Capture classification section over `classify_root`".

This is not a contradiction — one derivation per call is not a second answer to one question, which is what U8's fold was avoiding — but it is an unstated consequence that reaches a sibling slice's stated rule, and it decides whether `ReservedPaths::from` must be reachable from `giwri-cli` at all.

**Recommendation: fix** — one clause in item 77 naming what the command constructs, or (cleaner) give `classify_root` the `&ProjectConfig` and let it build both the boundary and the reserved set, so the third construction stays inside the engine beside the other two and the CLI keeps knowing nothing about `ReservedPaths`. Either is fine; the plan should pick one, because slice 2's rule enumerates sites by name and a later reader will check this one against it.

### U22 — `giwri status` resolves through the unanchored `resolve_project`, against the rule every other project command follows — **minor**

Bullet 7 says `giwri status` is "Read-only, through `resolve_project`", and item 77 repeats it. `resolve_project` exists (`project_resolution.rs:39`) and returns a `PathBuf`, discarding the anchor: it is `resolve_anchored_project(explicit).map(|anchored| anchored.path().to_path_buf())` (`:40`). The anchored spelling's doc argues at length that this is the seam to avoid:

> Checking a pathname and then opening it later are two resolutions of one name, and everything that happens between them happens to a directory nobody has proved anything about… So the descriptor is taken *first* and the marker is validated through it.
> — `crates/giwri-cli/src/project_resolution.rs:45-53`

`dispatch_capture` takes the anchored form and hands the anchor to every stage below it (`execute.rs:320-329`). A `classify_root(root: &Path, …)` re-opens the path, which is a second resolution — harmless for a read-only report in the sense that nothing durable follows it, but it means `giwri status` can report on a different directory than the `giwri.toml` it read.

**Recommendation: fix**, cheaply — either say why the unanchored spelling is acceptable here (the report is advisory and records nothing), or use `resolve_anchored_project` and give the classifier the `_at` spelling the rest of the walk family already has (`preserve_anchored_at`, `preserve_root_at`, `preserve_subtree_at`). The second costs one parameter and keeps the command in line with `capture`, `awaken` and `publish`.

---

## Questions

**Q3 — should `giwri status` come out of this slice now, rather than after another round?** Round 1's assessment named the trigger in advance: "if round 2 pushes it past the mid-forties without retiring anything, the `giwri status` command is the natural second cut (it consumes `classify_root` and nothing else consumes it)". The count is 47 and nothing was retired, so the trigger has fired on its own terms. The evidence for the cut is now better than it was at round 1: three of this round's nine findings (U18, U21, U22) exist only because `giwri status` needs a boundary, a reserved set and a resolver of its own, and none of them touches the reporting the slice is named for. The evidence against is also real and unchanged — `classify_root` has no other consumer, so a slice that builds it and does not use it is building a second sink to prove a factoring rather than to serve a command, and the equivalence test at item 35 would be its only justification. This is a maintainer call on the assessment's evidence, not a finding: the design is sound either way.

---

## What was verified and held

All on `f00f51b`, which is `main` at `1866f7e` plus plan documents.

- **The one-core-two-sinks factoring still holds, including the report accumulator.** `preserve_directory` (`:598-665`) and `observe` (`:684-751`) are the whole core; the report can be threaded as a `&mut` parameter through the recursion without touching what either returns, and shallowest-node and nested-exclude bookkeeping need only the parent's disposition, which the recursion has in hand. The fold's addition — that the two sinks share one report type — is implementable *inside* the core. What is not reachable is the crate boundary (U14).
- **The storing sink carries the accumulator harmlessly on the Summon path.** `capture_within_at` walks under `RefinedBoundary`, whose `conjoin` maps either side's `Skip` to `Skip` (`:334-341`), so after slice 1 no `Unmapped` can survive there and the unmapped list is empty by construction. The matched-entry bookkeeping still runs, which is inert rather than wrong.
- **The descent can still avoid preserving an empty tree, and the fold now says how.** `preserve_directory` calls `store.preserve_tree` unconditionally at `:660`, which is the trap round 1 flagged as a caution; bullet 5's new sentence — "the storing sink's directory hook is what decides whether a descended-but-empty directory writes a tree object; descent of an unmapped directory calls the listing hook only" — is the answer, and it is compatible with the code, since the two steps are separate statements in the same function.
- **`record_observation` really is the only constructor of `CaptureOutcome`** (`capture.rs:950-955`), so `host_warnings()` can only be populated there — which is what makes U14 a blocking plumbing question rather than a stylistic one.
- **The other three `preserve_*` root entries are one-line delegations**, so widening one return is a contained change: `preserve_root` → `preserve_anchored` (`:373`), `preserve_anchored` → `preserve_anchored_at` (`:398`), `preserve_root_at` → `preserve_anchored_at` (`:440-446`).
- **`ReservedNamePolicy::FirstSegment` exists and is what `preserve_root` fixes** (`capture_walk.rs:368-374`, `reserved_name_policy.rs:30-37`), so bullet 5's restated policy claim is exact.
- **Slice 2 delivers what this slice's `Consumes` line now depends on.** `f00f51b` puts `CaptureBoundary::reserved()` in slice 2's phase 3 and pins it in slice 2's phase-1 item 36, for a grant side and for a selection side built with `empty()`, and slice 2's `Review history` records the coordination explicitly. The dependency is real and satisfied; only the mechanism of reading it through a generic is open (U18).
- **No overlap or gap with slice 2 after both folds.** Slice 2's `Does not implement` still names `HostWarning`, `AdmissionCaptureFailure`, `classify_root`, `giwri status` and the machine-local file, and all five are in this slice's checklist. Slice 2 changes `capture`/`capture_at`/`capture_within*` (threading `ReservedPaths`) and this slice changes the same three again (threading `UnmappedPolicy`, widening the return); that is sequencing, not double ownership, and the `Consumes` line's "must be Complete" makes the order explicit. `record_observation` gains a parameter in each slice and already carries `#[expect(clippy::too_many_arguments)]` (`capture.rs:916-919`), so neither addition needs a new allowance. The one edge the two plans leave between them is U21.
- **The decision-8 correction is not contradicted here**, in either direction: this slice cites the parent's decisions 2, 3 and 4 only, and says nothing about the `SourceExcluded`/`IncludeExcluded` pre-checks or about reserved ancestors of a selection entry.
- **Item 53's `giwri init` round-trip is consistent with slice 2's generator.** Slice 2's init writes representable non-hidden non-build entries to `include` and representable hidden entries plus present build directories to `exclude`, omitting `giwri.toml` as reserved — so "immediately after `giwri init` in a populated root reports zero unmapped and zero unmatched" is true for a root of spellable names, and the entry-created-afterwards half is the decision-2 rule. (For a root holding an *unspellable* name the two slices meet at U16.)
- **The `(guard)` convention is otherwise applied correctly**, and the four correctly marked items each assert over a surface that exists today.
- **Layout (step 10).** `## Review history` is last, and everything above it is finding-free: no finding id, round number, probe label, record path, or "see Review history". The `**Date:**` line carries "(revised the same day after round 1)", which I do not count as residue — it is document metadata of the same form the converged sibling slice 1 carries ("revised the same day after rounds 1 to 5") and it points at no record and no finding. The `Review history` section itself is where every option-enumeration and transition lives, which is what the "Between rounds" requirement asks for, and it is the fullest such record in this family: every one of the thirteen entries names the rejected alternatives and the reason the chosen one fits.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 2 → 2. Flat, which is the signal to read carefully. It is not the same two: round 1's blockers were "the decision is unrecorded" (U1) and "the test is in the wrong crate" (U2), and both closed. Round 2's are both plumbing consequences of the paragraph that closed them, and they are narrower — each has a stated fix that changes one signature and one sentence. Flat count, falling depth. |
| **New findings per round, all severities** | 13 → 9 over a plan that grew from 39 to 47 items. Falling, and the severity mix improved (2/3/8 → 2/3/4). Four of the nine (U19–U22) are single-site precision defects that one editing pass closes. |
| **Second-order share** | 8 of 9 cite text the fold introduced — nominally 89%, well above the "the folds themselves are the defect source" threshold. That number needs its context: `ff7fcbd` rewrote most of the Design, so almost any finding this round *must* cite new text, and five of the eight are refinements of a rule the fold got substantively right. The part that is a genuine warning is the concentration: U14, U15 and U18 all land in the single paragraph round 1 asked for, which is the "one paragraph closes three findings" pattern the round-1 note hoped would prevent second-order defects and instead became their site. |
| **Checklist item count** | 47, up from 39, against ~30 guidance and slice 1's converged 28. Growth is **inherent, not a split signal**: every added item traces to a finding's decision (U1's two probe items, U4's dispatch item, U5's two config/guard items, U11's document split, U13's entry families), and the slice's *surface* is unchanged — same one command, same one file format, same one warning family, nothing new admitted. But round 1 pre-committed the mid-forties as the trigger to cut `giwri status`, and the trigger has fired (Q3). Retiring that command would drop roughly six items and three of this round's findings. |
| **Premise failures** | None, in either direction. Every claim the fold makes about `main` that I re-checked held exactly — `capture.rs:764/770/945-947`, `awaken_command.rs:1779`, `execute.rs:145-183`, `installation.rs:446`, `hermetic_store_tooling.rs:646/669`, `ReservedNamePolicy::FirstSegment`, the four test callers of `capture`. The fold's own `Review history` records that it re-verified each premise before editing, and my reading agrees with it in every case. |
| **Findings per decision** | Two decisions now carry three findings each, across both rounds. "The walk descends unmapped directories" carries U1, U13, U16, U17 — four, past the "question the decision" threshold on count, but not on substance: U16 and U17 are about the *edges* of the absorption rule, both have a stated correct answer, and the decision itself is the parent's and owner-settled. "The classification is a second sink over the same core" carries U2, U8, U14, U15, U18 — five, and this one is worth watching: every round so far has found that the classification's *plumbing* is under-specified in a new place. It has not yet been a finding against the factoring itself, which I checked again and which holds. |
| **Unmeasured premises** | None. Everything here is decidable by reading the tree; no spike is warranted. |

**Recommendation: another round.**

Two blocking findings mean the slice cannot be executed as written, but neither is a design failure — both are one signature and one sentence away, and the design they sit in survived a second reading. The line is converging on substance: thirteen of thirteen closed, no premise failed in either direction, and the remaining severity mass is precision rather than architecture.

The fold should decide Q3 **before** it edits, because the answer changes which findings need folding at all: cutting `giwri status` retires U18, U21 and U22 and takes the item count back under forty, leaving a slice whose whole content is the descent rule, the warning family and the refusal. If the command stays, U14's channel and U18's boundary type should be settled together, since both are about what the classification's two consumers are actually handed.

Failing a full fold, the minimum before execution is U14, U15 and U17: the first two are a contradiction the compiler will surface only after the executor has committed to a shape, and the third decides observable output — whether the sibling entries of an unnameable name beneath an unmapped directory are classified at all.
