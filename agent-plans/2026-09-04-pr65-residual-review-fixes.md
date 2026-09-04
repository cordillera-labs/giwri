# Plan: Resolve the residual PR #65 confirmation-round review findings

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Close the remaining confirmed findings from the round-3 reviews of PRs #65-#68 across the boundary-summon execution path. The work has four architectural threads: (1) make Git provenance a genuinely least-authority observation — a truthful version floor for the attribute-source neutralization, a scrubbed environment, and a descriptor-bound working directory so no pathname is re-resolved by the subprocess; (2) complete descriptor anchoring so that one held `ProjectAnchor` spans configuration, substrate, provenance, and preservation for both admission Capture and explicit boundary Capture; (3) make boundary records self-validating — fallible construction and decoding that refuse cross-family identities and untruthful provenance pairings, plus strict full-body validation on the history read path; and (4) make post-mutation Publish persistence failures truthfully ambiguous rather than silently discarding an applied external effect.

**Consumes:** the descriptor-anchored walk work merged from `agent/descriptor-anchored-walk` (multiline-aware alias drift check; `ReservedNamePolicy::refuses_nested_bytes`).
**Does not implement:** decomposition of `awaken_command.rs`, per-question recorded-history readers (both deferred with `DEFERRED.md` entries), and any CLI-side `Unrecorded` -> `publish_ambiguous` mapping beyond what already exists up-stack.

## 1. Regression tests first (red)

- [x] `git_provenance.rs`: simulated-version tests asserting provenance is absent for 2.40, 2.41, 2.42 and present at the chosen floor and above.
- [x] `git_provenance.rs`: environment-scrubbing test — a redirecting `GIT_DIR` (and friends) pointing at a second repository must not change the observation of the supplied root.
- [x] `git_provenance.rs` / `capture.rs`: a rename-during-observation test showing provenance still describes the held directory once the subprocess is bound to `/proc/self/fd/<N>`.
- [x] `git_provenance.rs`: `DirtySummary::decode` rejects counts above `i32::MAX`.
- [x] `capture.rs`: `capture_within_at` preserves through the held anchor; a root swapped between admission and an explicit Capture is refused rather than recorded as a mixed-root observation.
- [x] `boundary_failure.rs`: fallible construction/decoding refuses a foreign-family id, a `Direct` cause, a `Workflow` cause, and a `Boundary` cause naming another activation.
- [x] `exec_records.rs`: `ResolvedInputSet::decode` refuses an id of a foreign family (plus any sibling decoders found to share the omission).
- [x] `publish.rs`: every post-mutation persistence failure (encoding, preserve, begin, admit, finalize) surfaces as `PublishFailure::Unrecorded`.
- [x] `awaken_command.rs` integration: a failed command routed into a Publish and a failed Capture routed into a Publish both record a boundary failure rather than panicking.
- [x] `exec_records.rs`: strict `WakingResult` validation refuses an extra top-level member and malformed `terminal_evidence`; the history loader runs it.

## 2. Git provenance least authority

- [x] Raise the attribute-source floor to the release that actually honours the chosen mechanism, documenting the release-note basis in the surrounding voice.
- [x] Scrub the subprocess environment (`env_clear` plus an explicitly restated minimum, with global/system configuration pinned away).
- [x] Bind the subprocess working directory to the anchor's held descriptor via `/proc/self/fd/<N>` and drop `-C`; keep the confirm brackets as defence in depth and rewrite their comments to say what now closes the window.
- [x] `DirtySummary::decode` rejects counts the encoder cannot emit.

## 3. Anchoring completion

- [x] Add `capture_within_at(&ProjectAnchor, ...)` over an anchored subtree-preservation entry; keep `capture_within(&Path)` as a thin wrapper.
- [x] Awaken opens the `ProjectAnchor` first, reads `giwri.toml` through it, brackets substrate/cache opening with `confirm()`, threads the anchor through admission, and retains it in `Engine` for explicit boundary Captures.
- [x] Decide and document the `still_names` identity question (ctime or an explicit stated limitation).

## 4. Boundary record integrity

- [x] Fallible `BoundaryFailure` construction and decoding: record-family identity and a `Boundary` cause whose activation matches.
- [x] `ResolvedInputSet::decode` family check; sweep sibling decoders and fix any sharing the omission.
- [x] Missing runtime source availability in `cross_publish`/`cross_capture` becomes a recorded boundary failure, never a panic.
- [x] Strict full `WakingResult` validation used by the history read path.

## 5. Publish ambiguity

- [x] Every post-mutation persistence failure produces `PublishFailure::Unrecorded { outcome, reason }`.

## 6. Documentation and minors

- [x] Reconcile the normative Capture rules in `docs/boundary-summon-semantics.md` (and check `docs/state-transition-and-dataflow-semantics.md`) with the implemented single-entry-tree behaviour.
- [x] Re-export `SelectionEvidence` with `source()`/`include()`/`exclude()` accessors.
- [x] Rewrite `reachable_from` as an adjacency map plus worklist.
- [x] Hoist the repeated `render_success` envelope construction in `why_execution_command.rs`.
- [x] Make the authority-envelope vocabulary tables compiler-checked against their exhaustive matches and fix the overstating comment.
- [x] Add the two `DEFERRED.md` entries (awaken module decomposition; per-question record readers).

## 7. Validation

- [x] `bash scripts/dylint.sh` to completion.
- [x] `bash scripts/check.sh` to completion (architecture checks, formatting, pedantic Clippy, full workspace tests, coverage gate).
- [x] Snapshot, then `cargo clean`.
