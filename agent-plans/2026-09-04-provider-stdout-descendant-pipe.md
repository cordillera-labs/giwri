# Plan: End the provider invocation's process group when a descendant outlives the tool

**Date:** 2026-09-04
**Status:** Complete
**Scope:** The Nix provider transport in `crates/giwri-engine/src/hermetic_store_tooling.rs` bounds one invocation with two ceilings — wall-clock (`INVOCATION_CEILING`, answered as `NixStatus::Overdue`) and standard-output bytes (`SAID_CEILING`, answered as `NixStatus::Oversaid`). Both are enforced by the waiting thread, which ends the tool's whole process group. This plan closes the one path out of the wait that ends neither ceiling nor group: the direct child exiting on its own. The tool runs in a process group of its own and may leave a descendant holding the inherited standard-output write end, so the pipe stays open after the child is reaped and the reader thread's `read_to_end` never returns — the joining transport blocks past both ceilings. Completion becomes a property of the *stream* as well as the child: a child that has ended while the reader has not gets a short bounded grace to flush, after which the group is ended so the write end closes. Status attribution is unchanged: a breach still outranks, and an engine-initiated group kill after a clean child exit is never reported as the tool's own failure.

**Consumes:** the existing byte and wall-clock ceilings, `terminate_group`, and the reader-thread/`AtomicBool` breach signal already on this branch.
**Does not implement:** any change to `NixStatus`'s variants, to either ceiling's value or meaning, to standard-error containment, or to the downstream shape checks in `crate::hermetic_store_resolution` that judge a partial statement.

## Non-goals

- No new refusal code. A descendant outliving its parent is not a diagnosis this transport reports; the child's own status stands and the shape checks downstream judge what was read.
- No change to `giwri_sandbox`'s supervision primitive, which this transport deliberately does not share.

## 1. Tests first (red)

- [x] Add a specimen to `hermetic_store_tooling.rs`'s test module, in the existing overdue/oversaid fixture style: a tool that prints a short statement, forks a descendant that inherits standard output and holds it open, writes a heartbeat file, and then exits zero itself.
- [x] Assert the invocation returns promptly — well under both the wall-clock ceiling and the reader's own patience — rather than blocking on the descendant-held pipe.
- [x] Assert the answer carries the *child's own* status (`Succeeded`) and the statement it printed: an engine-initiated group kill is not the tool's failure.
- [x] Assert the whole group is dead afterwards, by the heartbeat-file idiom the overdue and oversaid specimens use (read the length, sleep, read again, assert it never grew).
- [x] Confirm the specimen fails against the current code by hanging rather than by asserting.

## 2. Implementation (green)

- [x] Add a named grace constant with a WHY comment explaining that a descendant may legitimately still be flushing, and that the grace is a bound on that flush rather than a budget for work.
- [x] Make the wait's completion account for reader closure: when the direct child has exited but the reader thread has not finished, wait out the grace and then end the process group so the write end closes and the join completes.
- [x] Keep the status rules exactly as they are: a breach outranks; a group ended after a clean child exit reports the child's real status with what was read.
- [x] Extend the module's prose to state the third way an invocation can fail to end, in the register of the surrounding sections.

## 3. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh` (architecture checks, formatting, pedantic Clippy denied, the workspace test suite, and the `scripts/coverage.sh` gate at 100% lines and functions)
- [x] Snapshot the fix, then `cargo clean`.
