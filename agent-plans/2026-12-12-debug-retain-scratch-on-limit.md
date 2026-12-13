# Plan: Retain Waking scratch after a limit failure for debugging

**Date:** 2026-12-12
**Status:** In Progress
**Scope:** Add an explicit `invoke`/`resume` debugging option that preserves a Waking's on-disk scratch directory only when its scratch watchdog reports a limit failure, and make the retained path discoverable from the terminal result and CLI output.
**Does not implement:** Automatic scratch inventories, retaining scratch for other failure kinds or successful Wakings, changing the authored Ritual contract, changing the scratch ceiling, or changing normal cleanup.

## 1. Specify observable behavior and tests first

- [x] Add engine tests proving default cleanup on scratch-limit failure, opt-in retention on that failure, and cleanup on success and unrelated failure even when retention is enabled.
- [x] Add CLI parsing/help and end-to-end coverage for the invoke flag and its visible retained-scratch location.
- [x] Decide and test how retained scratch is represented in the durable cleanup fact without claiming it was removed or failed to remove.

## 2. Carry the debugging option through execution

- [x] Add a command-local execution option and thread it through invoke scheduling to Waking terminal cleanup; keep ordinary invoke and resume cleanup unchanged unless explicitly selected.
- [x] Extend the explicit option through resume to any Waking admitted by the resumed branch, preserving its pinned definition. A Waking with an already-recorded terminal result remains terminal under the existing history rules.
- [x] On `scratch_limit_exceeded` only, release the live scratch lock while leaving the directory in the normal `.giwri/scratch/<waking-id>/` location; preserve normal sweep behavior for abandoned, unretained scratch.
- [x] Record the truthful retention disposition and path needed to inspect the retained directory, without harvesting scratch into CAS or treating it as a workflow output.
- [x] Print a clear diagnostic with the project-resolved scratch path and a cleanup command in human-facing invoke output; keep JSON output machine-readable and identify the retained path there.

## 3. Document, validate, and finish

- [x] Update scratch lifecycle and CLI documentation to distinguish default cleanup from explicitly requested debugging retention.
- [x] Run `cargo fmt --all --check`, `git diff --check`, and focused engine and CLI unit tests for retention, cleanup, reporting, and flag parsing.
- [ ] Complete the remaining architecture checks, pedantic Clippy, workspace test suite, and `scripts/coverage.sh` before marking this plan complete.

### Validation record

- Formatting and whitespace checks pass.
- Focused engine tests pass for watchdog-only retention and ordinary terminal cleanup. Focused CLI tests pass for invoke/resume option parsing and retained-path reporting; `cargo check -p giwri-cli` passes.
- The full workspace gate was attempted by the implementation Ritual: 528 tests passed and 124 failed. Failures include nested sandbox setup on this host, which lacks the installed helper and denies user-namespace creation (`EPERM`). This result is not a passing gate.
- `scripts/coverage.sh` cannot run because `llvm-tools-preview` is not installed. Architecture checks that require Git metadata also cannot run in the Ritual's captured worktree, where `.git` is intentionally absent.
- The implementation Ritual exhausted its declared implementation cycles before `deliver`; its captured output tree was no longer retained in the content store. The source changes were recovered from the recorded Codex session transcript and revalidated with the focused checks above. The first feature commit was rebased onto newer `origin/main` commits; that merge exposed and a follow-up commit fixed an invoke dispatcher path type error.
- The historical scratch-limit Waking is `waking:01a25803-1494-7ac3-a31a-8fb63fe41551` in GraphInstance `graph_instance:01a2579f-d54f-7fb3-912b-b949aac18c91`; its scratch directory has since been swept. Resume did not yet expose the retention flag, motivating the follow-up checklist item above.
