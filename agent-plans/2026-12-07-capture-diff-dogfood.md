# Plan: Compare captured GIWRI trees

**Date:** 2026-12-07
**Status:** In Progress
**Scope:** Provide a read-only GIWRI-native comparison of two stored tree content identities, suitable for inspecting changes between Captures and feeding a code review.
**Consumes:** `docs/portable-tree-and-effect-semantics.md`, `docs/storage-validation-and-verification.md`, `docs/storage-and-execution-view-semantics.md`, `docs/boundary-summon-semantics.md`, the existing Capture and Publish CLI conventions, and the tree/content store APIs.
**Does not implement:** Git integration, rename inference, mutation or publishing, implicit selection of a baseline, history rewriting, or a new Ritual node type.

Expose `giwri diff <before> <after>` for the two tree content IDs produced by Capture or another tree output. Compare immutable trees directly through the verified store, pruning equal subtrees, without requiring `.git` or materializing into the mutable project. Report added, deleted, and modified paths in stable order, including kind, symlink target, and portable executable-flag changes. For text file changes, supply a readable content diff usable by a reviewer; identify binary changes without treating their bytes as text. State explicit output limits and make truncation visible rather than silently presenting a partial diff as complete. Treat invalid IDs, non-tree inputs, missing/corrupt objects, and unreadable content as errors, not empty diffs. Provide a versioned machine-readable form alongside human-readable output, following existing CLI envelope conventions.

Choose and document exact text formatting and bounding based on existing project APIs. Do not change canonical tree identities, filesystem crossing authority, or stored history to implement this read-only projection. Do not infer that equal names or contents establish renames. A comparison cannot reconstruct content that is no longer retained.

## Step 1: tests first (red)

- [x] Add focused tree-comparison tests for identical and nested trees; additions, deletions, content and portable-mode changes; type transitions, symlinks and empty directories; stable order and equal-subtree pruning; malformed, missing and corrupt objects.
- [x] Add CLI behavior tests for captured trees, text and binary content, empty diffs, limits/truncation, invalid arguments, and human and machine output. Show that tests fail before implementing the feature.

## Step 2: implement (green)

- [x] Add the comparison at the appropriate store/engine seam using the existing verified readers; preserve the portable tree model and surface storage failures.
- [x] Add the CLI and protocol rendering, with bounded, explicitly indicated text/binary behavior. Document a reproducible Capture-to-review example.
- [x] Pass the new tests and update each checklist item when finished.

## Step 3: validation

- [ ] Run repository architecture checks, formatting, pedantic Clippy with warnings denied, the complete workspace test suite as appropriate, and `scripts/coverage.sh`; fix failures before marking this plan complete. Architecture checks, formatting, Clippy, and the workspace tests pass. `scripts/coverage.sh` currently fails its 100% function gate (workspace total: 99.82%); the new `diff_command`, `execute`, and `tree_comparison` modules have uncovered functions. The separate desktop check also fails its dependency advisory gate on `RUSTSEC-2026-0649` (`serde_json 1.0.151`) after its Rust tests pass.

## Interrupted dogfood evidence (2026-12-08)

The implementation Ritual was interrupted while its first `implement` Waking was active. Its GraphInstance is `graph_instance:01a2525a-0db0-73c2-8f05-0091055466ae`, with Activation `activation:01a2525a-0e14-7273-910e-89113a020b0d` and Waking `waking:01a2525a-2dfd-7af2-86c4-d9819f370534`. `giwri why activation` records no WakingResult, `ambiguous_retry = unsafe`, and no surviving stream fragment. The Activation cannot be resumed or replayed automatically. A separate run in `/home/sonic/.cache/giwri-feature-BKqH2H` has the same ambiguity at `graph_instance:01a25248-cc55-7693-88bc-4a58efe2b1d3`.

Partial source snippets and compiler logs from the current project's disk-backed `.giwri/scratch` were copied to [`interrupted-work/capture-diff-2026-12-08/`](interrupted-work/capture-diff-2026-12-08/). They were reviewed as recovery material, not treated as a successful Waking output. The Codex session directory and durable Ritual outputs were absent, so the interrupted agent session could not be resumed. The work continued directly in this checkout after explicit user authorization; neither ambiguous Activation was replayed.
