# Plan review round 1 — `agent-plans/2026-09-17-capture-unmapped-reporting.md`

**Plan:** `agent-plans/2026-09-17-capture-unmapped-reporting.md` ("unmapped paths are reported, and may refuse admission")
**Snapshot:** `166188d` ("docs(plan): fold slice 1 round 5 — the seven clauses before freeze"), read in the worktree `/home/sonic/Projects/Alex/giwri-capture` on branch `plans/capture-allowlist-review-6`. `166188d` is `main` at `1866f7e` plus plan documents only, so every code citation below is a citation of `main`.
**Round:** 1. A new review line, opened by the split the parent plan's round 6 recommended and the owner approved (`agent-plans/2026-08-29-plan-review-process-plan.md` §2, "Split branch"). There are no prior rounds for this line and therefore no lifecycle transitions; the parent (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md`), its round-6 record, and the two sibling slices are read as context, not as outstanding state.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (steps 1–11, plus "One round", "Plan layout", "Convergence assessment")
**Verdict:** `findings` — 13 new findings (2 blocking, 3 major, 8 minor) and 2 questions.

The slice's central claims are that the refusal is kept out of recorded history *by type* and that the traversal becomes one core over two sinks. The first holds: I traced every path a refusal could reach and none of them writes a durable fact. The second is buildable, but the plan under-specifies the descent it introduces, and the one genuinely new failure surface — what the walk does when an *unmapped* directory cannot be listed, or an entry beneath one cannot be named — is created by the design and answered nowhere in it. That is U1, and it is the finding that decides whether this slice can be executed as written.

---

## New findings

### U1 — descending unmapped directories converts a skipped subtree into a new hard admission refusal, and the plan tests around the case rather than through it — **blocking**

Today the walk never touches an unmapped subtree at all. `preserve_directory` reads the boundary and `continue`s before anything is inspected or opened:

```rust
// crates/giwri-engine/src/capture_walk.rs:637-642
let participation = boundary.participation(&pattern);
if participation == Participation::Skip {
    continue;
}
```

`Skip` is what slice 1 splits into `Excluded` and `Unmapped`, and slice 1 explicitly keeps the walk treating `Unmapped` as `Excluded` "because nothing reports the distinction yet". This slice changes that: unmapped directories are descended, "listing only" (Design bullet 4 and phase-2 line 54). Listing a directory is not free of refusals:

- `Directory::descend` is an `openat` with `O_DIRECTORY`, and `entry_names` duplicates that descriptor and reads it (`crates/giwri-threshold/src/anchored_walk.rs:1133-1149`). A directory the invoking account cannot read — mode `000`, mode `0711`, root-owned state under a developer's tree, a `lost+found` — refuses with `EACCES`, which the walk turns into `CaptureError::Unreadable` (`capture_walk.rs:752-762, 793-800`).
- Every *name* beneath the listed directory is checked before the boundary is consulted: `TreeEntry::check_name` at `:611` (→ `CaptureError::Unnameable`), the non-UTF-8 refusal in `sorted_names` at `:797-800` (`CaptureError::UnnameableBytes`), and `CapturePattern::new` at `:625-633` (→ `CaptureError::Unlocatable` for anything but the engine-reserved arm).

So after this slice, a project root containing an unreadable or oddly-named junk directory the author has *not* spoken for fails admission Capture outright, where before the flip it was captured and after the flip (slice 2, before this slice) it was silently skipped. That is not a warning the operator can act on at leisure: `giwri awaken` stops at `admit_graph_instance`. The walk's own contract says the refusal is deliberate — "Nothing is ever omitted to keep the walk going" (`capture_walk.rs:364-366`) — which is exactly why the new descent needs a stated answer rather than an inherited one.

The plan's tests go around the case. Line 33 pins a mode-`000` **regular file** beneath an unmapped directory, and the Design (bullet 4) justifies choosing a file with "a directory has no 'unreadable but listable' state; a file does" — true, and it is the reason the *directory* case is the dangerous one, not the reason to omit it. Line 34 pins an **unlistable directory at the excluded and engine-reserved positions** and asserts the walk succeeds — which is the same probe, deliberately placed at the two positions where descent stops, and not at the one position where descent is newly introduced.

**Recommendation: fix**, and the fix is a decision the plan has to record, not an edit the executor can pick. Options: (a) refuse, as every other unreadable node does, and say so — the operator's remedy is the `exclude` entry the report exists to elicit, and the message should say that; (b) classify an unlistable unmapped directory as a leaf, report it as one `capture_unmapped` warning, and descend no further — the shallowest-node rule already reports it under exactly that name, nothing beneath it can hold a grant entry that the author could have meant (the directory is unreadable on this host), and admission is unchanged from today; (c) refuse only under `refuse`, warn under `warn` — which couples a listing failure to a policy that is about disposition, and I would reject it. (b) is the one this slice's own premise argues for: the descent exists to classify grant entries beneath unmapped nodes truthfully, and a directory that cannot be listed has no entries to classify, so refusing the whole Capture buys nothing the warning does not already say. Whichever is taken, the same question must be answered for the name-level refusals in the second list above, and the phase-1 item at line 34 should gain the unmapped position beside the two it already covers.

### U2 — the phase-1 `giwri-definition` tests name a crate that cannot see what they assert, and no later phase puts anything in it — **blocking**

Phase 1's first bullet (line 28) asks `giwri-definition` for "classification unit tests over a synthetic listing", covering the shallowest-node rule, nested-exclude reporting under an include, engine-reserved names, "an unmapped symlink is one leaf warning", "a nested `giwri.toml` directory is one unmapped node", and "determinism across listing order". Every one of those is a fact about the **walk**, not about the relation:

- The relation's signature is `disposition(capture: &Capture, node: &CapturePattern) -> NodeDisposition` (slice 1, Design "The relation"); it takes one node at a time and has no listing, no ordering, and no node *kinds*, so a symlink, a directory and a regular file are indistinguishable to it.
- Engine-reserved names never reach it: slice 1 states "Engine-reserved names never reach the relation: the walk answers them first, as today", and the walk does answer them first, by consuming `CapturePattern::new`'s `EngineReserved` error at `capture_walk.rs:625-629`.
- Sorting and determinism are the walk's (`sorted_names`, `capture_walk.rs:793-808`, and the module doc's "names are sorted bytewise before anything is opened"), and link reading is the walk's (`observe`'s `NodeState::Symlink` arm, `:692-699`).
- The shallowest-node rule and the indented nested-exclude report are aggregations over a traversal; the parent puts them in `classify_root`, which the parent and this slice both place in `capture_walk.rs`.

Nothing in phases 2–4 adds or changes anything in `giwri-definition` — phase 2 is the engine, phase 3 the CLI, phase 4 documentation — so these red tests have no implementation coming, in that crate or anywhere the plan names. Either a `Classification` type and a listing-shaped classifier are being introduced into the definition layer (which would contradict the parent's placement and slice 1's decision that the relation is a pure per-node function), or the bullet belongs under `giwri-engine` beside line 37's `classify_root` test.

**Recommendation: fix** by moving the bullet to `giwri-engine` and stating that `classify_root`'s collecting sink is what it tests, with a synthetic *directory tree* (a `TempDir`) rather than a synthetic listing — the engine's other walk tests already work that way. Rejecting it in favour of a definition-layer classifier is defensible only with a design paragraph saying what that type is and which crate owns the listing; the plan should not leave the executor to invent it. `defer` is unavailable: this is the first red step, and line 37's engine-side equivalence test ("`classify_root` … returns the same per-node dispositions `preserve_root` acts on") only makes sense once the classification is known to live in one place.

### U3 — "the store is untouched" on a refusal is not achievable by the design the slice chose — **major**

Phase 1, line 39: "`UnmappedPolicy::Refuse` with any unmapped node → `AdmissionCaptureFailure::UnmappedRefused` listing the roots, and **no** `CaptureRecord` is written (the store is untouched)".

`capture_at` preserves before it records: `preserve_root_at` at `capture.rs:764-769` walks and writes every observed blob and tree into the same `ContentStore` the record would go to, and only then does `record_observation` at `:770` build the record, preserve its body and admit it (`:945-948`). The unmapped set is discovered *by* that walk — which is precisely the argument the Design's first bullet makes for putting the policy inside the engine at all ("the walk that discovers the unmapped set is the same walk that produces the tree the record names"). So at the moment the refusal can be decided, every included byte is already durable. The parenthetical asks for the one thing the chosen design gives up.

The claim that matters is true and testable: no `CaptureRecord` body is preserved and nothing is admitted to the registry, so the refusal leaves no fact any replica can read — the history argument in decision 4 survives intact.

**Recommendation: fix** — restate the test as "no `CaptureRecord` is preserved and the registry admits nothing", assert over the registry rather than the store, and add one Design sentence saying that a refused admission leaves the observed content objects in the CAS, unreferenced by any record and reclaimable, because the alternative is a second traversal the Design rejects for good reason. The alternative fix — classify first, walk second — is the two-phase shape the Design already argues against, and it doubles the listing cost of every successful Capture to make a refusal cheaper; I would reject it.

### U4 — "`execute.rs` unchanged" cannot hold once `giwri status` is a bare top-level command — **major**

The Design (bullet 2) and phase 3 (line 63) both say `execute.rs` is unchanged, and `execute.rs` is absent from the `Consumes` line. But `giwri status` is specified as a bare top-level command (Design bullet 7), and the top-level dispatch is an exhaustive match on `Command` in that file:

```rust
// crates/giwri-cli/src/execute.rs:145-183
let (file, document_command) = match &cli.command {
    Command::Ritual { action } => return dispatch_ritual(&cli, action, out, err),
    …
    Command::Capture => return dispatch_capture(&cli, out, err),
    …
};
```

A new `Command::Status` variant in `cli.rs:54` makes that match non-exhaustive; the command also needs its own `dispatch_status` beside `dispatch_capture` (`:320`) to resolve and hold the project anchor, and an exit-code decision of its own. The sentence the plan means — *`execute.rs`'s pre-flight `MachineWarning` vector is unchanged, because the validate/plan/why path runs no Capture* — is true and worth keeping; the file-level claim is false.

**Recommendation: fix** — narrow the sentence to the pre-flight vector, add `execute.rs` and the `Command` enum to `Consumes`, and give phase 3 an item for the `cli.rs` variant plus the `execute.rs` dispatch arm and its exit code. The exit-code half is already possible and has precedent: `execute.rs:293-300` and `:435` both return `EXIT_FAILURE` from a *successfully rendered* report (`report.sound`, `sound`), which is exactly the shape "non-zero exit under `refuse` with unmapped nodes" needs.

### U5 — the local-configuration tests and the hermetic regression guard both require `std::env::set_var`, which this workspace forbids — **major**

Phase 1, line 43 asks for "`GIWRI_CONFIG` override honoured"; line 44 asks for a guard "with `GIWRI_CONFIG` set in the parent". Both need the test process to set an environment variable, and the workspace has settled that it cannot:

> `std::env::set_var` is `unsafe` in the 2024 edition, and this workspace forbids `unsafe` outright, so an environment-reading search that could only be tested by setting the environment could not be tested at all.
> — `crates/giwri-sandbox/src/installation.rs:411-418`

The same sentence appears at `crates/giwri-engine/src/hermetic_store_tooling.rs:369` and `crates/giwri-engine/src/waking.rs:3145`, and the conformance suite works around it by asserting the *absence* of a variable the test process genuinely carries: `assert!(std::env::var_os("CARGO_PKG_NAME").is_some());` followed by the exclusion assertion (`crates/giwri-engine/src/hermetic_store_conformance.rs:1378-1420`). The workspace's answer for an env-reading resolver is `HelperSearch`: a value "constructed from the host by `HelperSearch::of_this_process` and by hand everywhere else, which is what lets the ordering be tested against real directories without any test mutating the process environment" (`installation.rs:411-425`), with `NixEnvironment::of_this_process`/`passing` (`hermetic_store_tooling.rs:646-667`) the second instance of the pattern.

This is also the only production environment read the CLI would have: today `crates/giwri-cli/src/` reads `std::env::var` exactly once, inside a test (`why_execution_command.rs:2941`). So the shape is being set here for the first time in this crate, and setting it wrong is a coverage problem as well as a testability one.

**Recommendation: fix** — state in the Design that `local_config.rs` resolves through a value constructed once from the host (`of_this_process`) and by hand in tests, the way `HelperSearch` does, and restate line 44's guard as what can actually be asserted: that `PASSED_VARIABLES` is still exactly `["HOME", "NIX_SSL_CERT_FILE"]` (`hermetic_store_tooling.rs:646`) and that a real ambient variable is excluded from a hermetic child and from a Waking environment, in the shape `no_ambient_engine_environment_reaches_a_nix_backed_payload` already uses. That guard is stronger than the one proposed, because an allowlist assertion catches a widening for *every* future variable rather than for `GIWRI_CONFIG` alone — which is what the Design bullet says the guard is for.

### U6 — the `HostWarning` → `MachineWarning` mapping is homed against the precedent the plan cites — **minor**

The Design (bullet 2) and phase 3 (line 63) put the mapping in `error_code.rs`, citing `SANDBOX_HELPER_SHADOWED_CODE` as "the precedent for a coded warning outside `warning_code`'s exhaustive match". The precedent splits the other way: `error_code.rs:47` holds only the code constant, and the construction lives in a dedicated report module — `crates/giwri-cli/src/sandbox_warning_report.rs:14-32`, `shadowed_helper_warning`, which imports the constant. The parallel module for this family already exists and its doc claims exclusivity:

> This module is the one place that turns [`giwri_definition::CaptureWarning`] into the two shapes the binary reports.
> — `crates/giwri-cli/src/capture_warning_report.rs:1-8`

Putting host-warning construction in `error_code.rs` both departs from the precedent and quietly falsifies that sentence.

**Recommendation: fix** — keep `CAPTURE_UNMAPPED_CODE` and `CAPTURE_PATTERN_UNMATCHED_CODE` in `error_code.rs` beside `SANDBOX_HELPER_SHADOWED_CODE`, and construct the `MachineWarning`s in a `host_warning_report.rs` (or in `capture_warning_report.rs` with its doc widened to say it turns both families into the two reported shapes, which is the smaller edit and keeps one place for Capture warnings).

### U7 — the `AdmissionCaptureFailure`/`UnmappedPolicy` signature change reaches three sites the slice does not name, one of which it would break — **minor**

Phase 3, line 65 widens `project_resolution::capture_failure` to `AdmissionCaptureFailure`. That function has a second caller, which has no admission failure to give it:

```rust
// crates/giwri-cli/src/project_resolution.rs:212-216
pub(crate) fn still_anchored(anchored: &ProjectAnchor) -> Result<(), GiwriError> {
    anchored
        .confirm()
        .map_err(|error| capture_failure(anchored.path(), error))
}
```

`ProjectAnchor::confirm` returns `Result<(), CaptureFailure>` (`crates/giwri-engine/src/capture.rs:702-711`), and `still_anchored` is used by `capture_command.rs`, `awaken_command.rs` and `publish_command.rs`. Two more sites move with the change: `every_capture_failure_kind_maps_to_a_stable_exec_error_kind` (`crates/giwri-cli/src/capture_command.rs:236-279`) constructs five `CaptureFailure` values and passes each to `failure`; and `crates/giwri-cli/src/publish_command.rs:463,479` calls `giwri_engine::capture` inside its test module, so it is a **fourth** caller of `capture` that the `UnmappedPolicy` parameter reaches — the plan counts only "the three in-crate test callers" (line 39), which is right for `giwri-engine` and incomplete for the workspace.

**Recommendation: fix** — name the three sites in phase 3, and say which way `still_anchored` goes (wrapping in `AdmissionCaptureFailure::Capture`, or keeping a `CaptureFailure`-taking helper that the widened function delegates to; the second keeps the displaced-root refusal's code path untouched, which is what its "one spelling for every stage" doc argues for).

### U8 — `classify_root`'s signature carries a reserved set the boundary already holds — **minor**

The Design (bullet 5) gives `classify_root(root, boundary, reserved) -> Classification`. After slice 2, the reserved set is inside the boundary: "`capture_walk.rs`: `CaptureBoundary::new(&Capture, &ReservedPaths)`" (`agent-plans/2026-09-17-capture-allowlist-flip.md`, phase 3), and the relation consults it as the first rule. A second `reserved` parameter is either a duplicate of what `boundary` carries or a different set the walk applies itself — and the plan does not say which, nor which `ReservedNamePolicy` the classification runs under (`preserve_root` fixes `FirstSegment`, `capture_walk.rs:368-374`, and `preserve_anchored` takes it as an argument).

**Recommendation: fix** — drop the parameter and take the reserved set from the boundary, or say what it is for (the status report marking reserved paths under included is a plausible reason, and if so it should be stated), and state the reserved-name policy.

### U9 — `admit_graph_instance` has no warning vector, so "both sites already thread one" is true of the caller and not of the function — **minor**

The awaken admission site is `admit_graph_instance` (`crates/giwri-cli/src/awaken_command.rs:450-482`), whose signature is `(anchored, config, content, registry) -> Result<AdmissionCapture, GiwriError>` and which discards `outcome.warnings()` entirely — the authored narrowing warnings reach the operator on that path only because `run_observed` seeds them from the configuration at `:1701`. The `&mut Vec<MachineWarning>` the plan relies on is `run_observed`'s (`:1671`), two frames up.

**Recommendation: fix** — one clause in phase 3 saying `admit_graph_instance` gains the warning vector (and the resolved policy) as parameters, and one sentence noting that `CaptureOutcome::warnings()` is currently unread on the awaken path, so the host warnings are the first thing to come out of the outcome there.

### U10 — `DEFERRED.md` has no "rejected" status — **minor**

Phase 4, line 73: "`DEFERRED.md`: entry for size-based admission budgets (rejected for now, with the reason)". The file's format comment fixes the vocabulary:

```text
- **Status:** Pending | Completed | Cancelled
```
— `DEFERRED.md:6-11`

and its header says the file "should not preserve superseded design questions as if they were still open" (`:3`). A size budget that is deliberately not being built is either `Pending` (deferred with a reason, which is what the `.gitignore` entry at `:13-18` is) or `Cancelled`.

**Recommendation: fix** — say `Pending`, matching the sibling entry the same parent plan already wrote, or `Cancelled` if the owner means it is not coming back. This is the same defect slice 1's round 1 raised as P9; it is worth fixing once in both.

### U11 — the machine-local file and `GIWRI_CONFIG` are documented only in a Capture-semantics document, against the repository's own placement of host-level overrides — **minor**

Phase 4, line 71 documents "the machine-local configuration file, and `GIWRI_CONFIG`" in `docs/boundary-summon-semantics.md`. The one existing host-level environment override is documented in the host-integration document, in six places: `GIWRI_SANDBOX_HELPER` at `docs/packaging-and-host-integration.md:229, 237, 263, 295, 297, 400` (with `GIWRI_REQUIRE_SANDBOX` at `:158`), which `CLAUDE.md` indexes as "install layout, the sandbox helper's AppArmor profile, helper path resolution". An XDG search path and a `GIWRI_CONFIG` override are the same class of fact.

**Recommendation: fix** — document the file's *effect on Capture* in `boundary-summon-semantics.md` (which is where the plan is right to put it) and its *location, search order and override* in `packaging-and-host-integration.md`, with a cross-reference. Keeping both in one document is defensible only if the argument is made; silently opening a second home for host-integration facts is not.

### U12 — phase 1 is labelled "(red)" but several of its items are green on arrival, and the slice drops the convention its sibling adopted for exactly this — **minor**

Line 34 ("an excluded directory and an engine-reserved directory are never listed … the walk succeeds") is today's behaviour and stays today's behaviour: `preserve_directory` `continue`s on `Skip` (`capture_walk.rs:639`) and consumes the `EngineReserved` pattern error (`:625-629`) before anything is opened. Line 44's allowlist guard passes on arrival by construction (`PASSED_VARIABLES` is already a two-element allowlist, `hermetic_store_tooling.rs:646`). Line 35 ("a directory that is only an ancestor of an include yields no warning") is green the moment `Traverse` exists, which is slice 1's. Slice 1 solved this in its round-1 fold with a `*(guard)*` marker and a sentence at the head of its checklist ("Items marked *(guard)* pass on the `0.4.0` tree and exist so a regression is named rather than discovered"); this slice does not carry it.

**Recommendation: fix** — adopt the same marker and sentence. It costs one line and it tells the executor which red is "not implemented yet" and which red is "you broke something".

### U13 — unmatched-entry detection is specified only for the case the relation already answers — **minor**

Design bullet 5 says "`UnmatchedPattern` is computed against the full listing the walk now has", and line 36 works the case through for excludes: an `exclude` beneath an unmapped ancestor is matched against the listing, and an `exclude` beneath another `exclude` is `exclude_covered_by_exclude` from the relation and never a host warning. Two things are left unstated:

- An **`include`** beneath an exclude (`include = ["a/b/"]`, `exclude = ["a/"]`): the walk stops at `a/` and never learns whether `a/b/` exists, so it cannot answer "unmatched". Slice 2's `include_entirely_excluded` does answer it at the authored location — but line 36 says this only about excludes, and the executor has to derive the include half.
- Who does the bookkeeping. The relation answers *containment* (`Included` for a node beneath an include), not *existence* of the entry itself, so some component must compare each visited node against each grant entry for equality and carry the matched set out of the walk. That is the sink's job under the Design's own model, but nothing says so, and it is the one piece of state the storing sink must now carry that it does not carry today.

**Recommendation: fix** — one sentence extending line 36's rule to includes with the relation's warning named, and one clause in phase 2 saying the sink accumulates the matched-entry set.

---

## Questions

**Q1 — Under `refuse`, should a refused admission leave the observed content in the CAS, or should the slice say something about it?** U3 establishes that it does, unavoidably, under the one-traversal design. The bytes are unreferenced by any record, so nothing in history points at them and `docs/payload-release-and-cremation-semantics.md`'s machinery can reclaim them — but a project whose operator has set `unmapped = "refuse"` precisely to keep content out of durable storage may read "the Capture was refused" as "nothing was written", and be wrong. This is not a finding because the design is sound and the alternative is worse; it is a question about whether one sentence belongs in `docs/boundary-summon-semantics.md` beside the refusal, and whether the refusal message should say it.

**Q2 — Is `capture`'s `UnmappedPolicy` parameter worth having at all, given it has no production caller?** The Design's fourth bullet establishes (correctly — I checked all four call sites: `instance_recovery.rs:1119` and `:1183` inside `#[cfg(all(test, target_os = "linux"))] mod tests` at `:967`, `publish.rs:3517` inside `#[cfg(test)] mod tests` at `:2825`, and `publish_command.rs:479` inside `#[cfg(test)] mod tests` at `:458`) that every caller of `capture` is a test, and that production threads the policy only through `capture_at`. The plan then still gives `capture` the parameter and the `AdmissionCaptureFailure` return, so four test call sites change to pass `Warn` and unwrap a wrapped error for a behaviour none of them exercises. The alternative — `capture` keeps `CaptureFailure` and always behaves as `Warn`, with the policy on `capture_at` alone — makes the pair asymmetric, which is arguably worse for a function whose whole doc is "`capture_at` against a root the caller already holds". I have no basis to call either wrong, but the fold should say which it chose and why, because the answer decides four test edits and one exported type's shape.

---

## What was verified and held

All on `166188d`:

- **The refusal genuinely cannot reach recorded history, on every path.** The explicit-Summon catch-all is `Err(failure) => failed(self, failure.to_string())` in `Engine::cross_capture` (`awaken_command.rs:1145-1167`), and it is handed the result of `capture_within_at`, which returns `CaptureFailure` (`capture.rs:846-908`) — a type with five variants, none of them a policy refusal (`:454-470`). The awaken admission path calls `capture_at` from `admit_graph_instance` (`:450-482`), which is reached from `run_observed` at `:1779` *before* the `Engine` is constructed, so a refusal there returns a `GiwriError` from the whole invocation and no Activation, Waking or `BoundaryFailure` exists to carry it. The type split does what the plan claims, on both paths, including the one the brief asked me to check.
- **The refusal is decided before any record exists.** `capture_at` walks at `capture.rs:764-769` and records at `:770`; `record_observation` builds the record at `:932-940`, preserves its body at `:945` and admits it at `:946-948`. A check between the two writes no record and admits nothing. (What it does *not* leave untouched is the content store — U3.)
- **`capture` has no production caller.** Verified in full; the four call sites and their test regions are enumerated in Q2 above. The plan's claim of "`instance_recovery.rs` ×2, `publish.rs` ×1" is exactly right for `giwri-engine`.
- **`capture_failure`'s five-arm match is as described** (`project_resolution.rs:219-229`: `Refinement`, `Observation`, `Encoding`, `Storage`, `Displaced`), and `awaken_command.rs:476` really does fold every `capture_at` error into `admission(error.to_string())` → `ExecErrorKind::GraphInstanceAdmission`, so the plan's "the `Capture(_)` arm keeps today's mapping" preserves the existing code exactly.
- **`SANDBOX_HELPER_SHADOWED_CODE` is the precedent the plan says it is, for the *constant*.** `error_code.rs:47`, beside `warning_code`'s three-arm exhaustive match over `CaptureWarningKind` (`:36-42`) — so a coded warning that is not a `CaptureWarningKind` has a place to live without widening that match. (Where the *construction* goes is U6.)
- **`every_capture_and_publish_infrastructure_exec_error_kind_has_a_stable_code` exists** at `error_code.rs:1116` and is the right test for `ExecErrorKind::CaptureUnmappedRefused` to join.
- **A bare `status` is free.** `Command` (`cli.rs:54-183`) declares `Init`, `Validate`, `Inspect`, `Why`, `Ritual`, `Awaken`, `Reclaim`, `Capture`, `Publish` and nothing else; `Status` exists only as `RitualCommand::Status` (`cli.rs:271-274`), reached through `Command::Ritual`. The two coexist without a clap collision.
- **`CapturePayload.warnings` is `outcome.warnings().len()`** (`capture_command.rs:19-31`), and the envelope's array is the `warnings` vector `run_anchored` seeds with `capture_warnings(&config)` at `:117` and hands to `render_success` at `:143-148`. `capture_warnings` maps `config.capture.useless_narrowing()` (`capture_warning_report.rs:17-30`) — the same set `record_observation` puts on the outcome (`capture.rs:950-954`) — so the two counts agree today, and summing both families into the payload keeps them agreeing once host warnings join the vector. The plan's line-45 test is well-posed.
- **No file is opened for a node that does not participate today, and the descent can keep that property.** `leaf` reads bytes only under `Take` (`capture_walk.rs:779-791`), and kind detection is `Directory::inspect` → `fstatat(…, AT_SYMLINK_NOFOLLOW)` (`anchored_walk.rs:643-649`), which is a `stat`, not an open — so a mode-`000` regular file beneath an unmapped directory is classifiable without being read, and the plan's line-33 test is achievable as written. The same call is why links are never followed: `inspect` answers `NodeState::Symlink` and `observe` reads the link target rather than descending (`capture_walk.rs:692-699`), so "an unmapped symlink is one leaf warning with no descent" is correct by construction.
- **`RefinedBoundary` stops descent where the slice needs it to.** `conjoin` (`capture_walk.rs:335-341`) maps either side's `Skip` to `Skip`, and slice 1 re-derives it so either side's `Unmapped` collapses to `Excluded` — so a narrowing Summon's walk can never see `Unmapped`, which is what makes "an explicit Capture Summon classifies nothing as unmapped" a property of the type rather than a rule this slice has to enforce. The plan's line-32 test asserts exactly that and is redundant with slice 1's `conjoin` table only in part: the "cannot be refused by any `UnmappedPolicy`" half is this slice's own and is worth keeping.
- **"One generic traversal over a sink" is implementable.** The core is `preserve_directory` (`:598-665`) plus `observe` (`:684-751`), and the only store-touching steps are `store.preserve` in the two leaf arms, `store.preserve_tree` at `:660`, and the `Preserved` proof threaded through `Subtree` — all of which can become associated-type work on a sink while the listing, the sorted-name order, the reserved-name policy, the boundary question and the `Traverse`-and-unpopulated prune (`:710-712`) stay shared. The four other public entries reduce to it: `preserve_root`/`preserve_anchored`/`preserve_root_at` are one-line delegations (`:368-446`), and `preserve_subtree_at` (`:511-592`) adds a prefix descent and a file-valued-source arm *above* the core rather than inside it, so `classify_root` covering only the root shape is coherent. One caution for the executor rather than a finding: `preserve_directory` calls `store.preserve_tree` unconditionally, including for a directory whose entries all dropped out, so a naive shared core would have the storing sink write an empty tree object for every descended unmapped directory. Harmless to identity (no entry is added to the parent, and every empty tree is one content address), but the plan's "listing only" reads as "touches nothing", and phase 2 should say which sink hook the descent calls.
- **Shallowest-node and nested-exclude reporting are within what a sink can know.** A node is the shallowest of its class when its parent's disposition differs, which the traversal has in hand at the moment it recurses; the indented nested-exclude report needs the nearest `Included` ancestor, which is the same state. `Excluded { by: ExcludeIndex }` (slice 1) carries the authored exclude for the "why" column without a second containment scan. Nothing in the report asks the sink for something the traversal does not already hold.
- **A successful report with a non-zero exit has precedent**, so `giwri status`'s "exit non-zero under `refuse`" does not need a new mechanism: `execute.rs:293-300` returns `EXIT_FAILURE` on `!report.sound` after rendering, and `:435` does the same for the validate path.
- **The machine-local file contradicts no document.** Nothing in `docs/` claims GIWRI has no machine-local configuration; the only adjacent statements are `docs/decentralized-project-state.md:319` ("no machine-local auto-increment key may be the sole durable identity for mergeable state") and `docs/roadmap.md:56`, both about durable identity rather than local policy, and both consistent with decision 4. `giwri_local_schema` versions a file that is not an authored surface and never reaches an identity, so it does not touch the `SCHEMA_TABLE` law in `docs/authored-surface-schema.md` §"Schema versions". `GIWRI_CONFIG` cannot leak into a payload: `PASSED_VARIABLES` is a two-name allowlist (`hermetic_store_tooling.rs:642-646`) and a Waking's environment is composed rather than inherited (`no_ambient_engine_environment_reaches_a_nix_backed_payload`, `hermetic_store_conformance.rs:1377-1420`). The plan's reasoning here is sound; only the *test* it proposes is not (U5).
- **`local_config.rs` has a home.** `crates/giwri-cli/src/` has no configuration reader and no XDG handling today (`lib.rs` declares 23 modules, none of them one), so the plan is right that this is the first, and right to put it in the CLI rather than lower.
- **No overlap or gap with slice 2 on the `unmapped` key.** Slice 2 parses it and documents it "as parsed — its effect is documented by slice 3" (`2026-09-17-capture-allowlist-flip.md`, phase 5), and this slice's phase 4 documents the effect. Slice 2 also owns the record-byte pin, and this slice's line 81 re-runs it "with the policy now read", which is the right division. `HostWarning`, `AdmissionCaptureFailure`, `classify_root`, `giwri status` and the local file are all in slice 2's `Does not implement` and all in this slice's checklist; I found nothing owned twice and nothing owned by neither.
- **Layout (step 10).** `## Review history` is last and is the only place a round, a fold or a sibling review record is named. Above it I found no finding id, no round number, no probe or record path, and no "superseded" narrative; the references to the parent's decisions and to the sibling slices are consumed-design citations, which is what the `Consumes` convention is for. No residue.

---

## Convergence assessment

| signal | reading on this line |
| --- | --- |
| **Blocking findings per round** | 2, at round 1. No trend yet. Both are in the half of the slice that is genuinely new — the descent and where the classification lives — rather than in the reporting or the type split, which verified clean. |
| **New findings per round, all severities** | 13 over a 39-item plan. Eight are single-site precision defects (a doc home, a status word, a signature, a marker convention) that one editing pass closes; the two blockers and U3/U5 are the ones that need a decision. |
| **Second-order share** | Not applicable at round 1 — there is no previous fold. For round 2 the number to watch is how many findings cite the U1 fold, because U1's answer changes the descent rule the whole slice is built on. |
| **Checklist item count** | 39, against the ~30 the split recommendation named and the 28 slice 1 converged at. Above guidance but defensible for the only slice whose surface is new: the count is driven by a genuinely new command, a new file format and a new warning family, not by accretion. Worth watching: if round 2 pushes it past the mid-forties without retiring anything, the `giwri status` command is the natural second cut (it consumes `classify_root` and nothing else consumes it). |
| **Premise failures** | None to record. Every claim I called false I read in its surrounding code, and the two I most expected to fail — the type-split argument and "`capture` has no production caller" — both held exactly as written. |
| **Findings per decision** | Two decisions draw more than one finding. "The walk descends unmapped directories" draws U1 and U13 (and U3 indirectly, since the single traversal is what puts the refusal after the writes) — at two, below the "question the decision" threshold, and the decision itself is the parent's and well argued. "The classification is a second sink over the same core" draws U2 and U8, both about *where* things live rather than whether the factoring works; the factoring I checked and it holds. |
| **Unmeasured premises** | None. Everything here is decidable by reading the tree; U1's two candidate answers are design choices, not measurements, and the permission behaviour they turn on is settled by `openat(O_DIRECTORY)` semantics rather than needing a spike. |

**Recommendation: another round.**

The slice does not clear the owner's bar — U1 and U2 are both "cannot be built as specified", and U1 in particular would be discovered by the executor only as a test failure in somebody's CI checkout with an unreadable directory in it, which is the worst place to discover a descent rule. But the shape of this line is good: the two arguments the slice rests on — that the refusal is kept out of history by type, and that the traversal factors into one core over two sinks — are the hardest things in it and both survived reading. What is missing is mostly the perimeter: which crate holds the classification, what the descent does when the filesystem says no, and where four CLI-side facts live.

One note for the fold rather than a finding: U1, U2 and U8 all come from the same seam — the slice describes the classification as a thing that exists ("`Classification`", "the collecting sink") without ever saying which crate declares it, what it contains, or what it is asked. One paragraph in the Design naming the type, its crate and its members would close all three at once and would probably prevent the second-order findings that this kind of gap tends to generate in round 2.

Failing a full fold, the minimum before execution is U1, U2 and U4: the first creates a failure mode the plan never answers, the second sends the first red step to a crate that cannot hold it, and the third tells the executor a file is unchanged that the compiler will not let them leave unchanged.
