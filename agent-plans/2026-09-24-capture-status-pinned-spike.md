# Plan: measure a shared Capture traversal at the pinned base

**Date:** 2026-09-24
**Status:** Complete
**Scope:** Run slice 4's bounded traversal spike on `main` at `d926f3d`, without merging the spike or adding a classifying reader.
**Consumes:** `agent-plans/2026-09-17-capture-status-command.md` on the capture slice branch, whose step 0 fixes the question and reading before implementation.
**Unblocks:** the implementation shape of the store-free `giwri status` classifier.
**Does not implement:** the classifier, a CLI command, a new public item, or any change outside `capture_walk.rs` beyond this note.

## Question and reading fixed before code

On this exact base, `preserve_directory` and `observe` hold 105 non-comment lines (56 and 49). How many stay shared when the content store moves into a storing sink, and how many become sink dispatch? How many statements would a listing-only classifier beside the storing walk restate while sharing `capture_containment`, `sorted_names`, `check_name`, `CapturePattern::new`, and the descent rule? Can a sink express its directory and node results (with `populated` beside the directory result), one report on a boundary Skip, entered/left descent hooks, and an accumulator slot without changing the five public `preserve_*` signatures or moving `observe` off eight arguments?

**Reading:** If fewer than 35 of the 105 lines become sink dispatch and no public signature changes, take the sink-generic core. Otherwise take a listing-only walk beside the storing core. This is the original criterion, not a recalculation against slice 1's 108-line frame. Measure the current slice base separately afterward to see whether the conclusion is sensitive to that change.

## Implementation checklist

### 1. Guard existing behavior

- [x] record the current `giwri-engine` test count and the capture tree digest assertions before refactoring: `cargo test -p giwri-engine --lib --quiet` on `d926f3d` passed 835/835; the digest contracts are exercised by `two_walks_of_one_tree_and_two_roots_of_one_content_all_agree`, `a_subtree_walk_matches_the_whole_project_walk_restricted_to_it`, and `the_four_authored_boundaries_each_select_what_they_say`
- [x] preserve those same tests and digest assertions after refactoring: `cargo test -p giwri-engine --lib --quiet` passed 835/835; `cargo test -p giwri-engine --quiet` passed 835 unit tests plus the package integration test, with two intentionally ignored tests

### 2. Bounded refactor

- [x] move the store into a storing sink and make the two frames generic over a sink that declares directory/node results, `populated`, Skip reporting, entered/left hooks, and an accumulator slot
- [x] keep all five public `preserve_*` signatures and the published re-export list unchanged; add no collecting sink or classifying entry

### 3. Evidence and cleanup

- [x] record the shared/dispatch line counts, restated statements under the alternate walk, trait fit, signature changes, public surface comparison, engine test parity and digest parity in one table
- [x] run `cargo test -p giwri-engine`, then clean the spike worktree's build artifacts and leave the branch unmerged

## Result

| Measure | Result |
|---|---|
| Original decision | Sink core if fewer than 35 of the 105 non-comment frame lines become dispatch |
| Shared frame logic | 97/105 lines remain traversal, containment, ordering, filtering, refusal, and descent logic |
| Sink dispatch | 8/105 call-site lines (`accumulator`, `skipped`, `finish_directory`, `entered`, `left`, `symlink`, `directory`, `file`); 7.6%, below the original 33.3% cutoff |
| Alternate listing-only reader | It could call the five named shared helpers/rules, but would still restate per-entry relative-path construction, filtering/order control flow, boundary Skip handling, descent/populated decisions, and host-kind branching. A literal statement count is not measurable without implementing that second walk; no second walk was added merely to manufacture that count. |
| Trait fit | Fits the existing walk: `Directory`, `Node`, and `Accumulator` are sink-associated; `populated` stays core-owned beside the directory result; Skip and descent hooks cover the paths a classifier must observe; the storing sink's hooks are no-ops |
| Public signatures and exports | All five existing `preserve_*` signatures and the published re-export list are unchanged; no classifier/collecting sink was added |
| Behavior parity | `cargo test -p giwri-engine --lib --quiet`: 835/835 before and after; package test: 835 unit tests + 1 integration test passed after. The three named digest contracts passed in both runs. |
| Decision | The pinned-base measurement meets the fixed criterion; take the sink-generic core into slice 4. Keep this spike unmerged. |
