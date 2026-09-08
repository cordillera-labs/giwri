# Plan: Standalone Capture — mutable project state into preserved immutable trees

**Date:** 2026-08-27
**Status:** Complete
**Scope:** M2 slice S9. Implement Capture as the ingress operation from a mutable
project root into immutable GIWRI state: a deterministic canonical filesystem
walk bounded by `giwri.toml` alone, a frozen v1 `TreeRecord` built bottom-up,
durable Preserve of every novel value, and a single `CaptureRecord` observation
admitted afterwards. Git provenance rides along as an observation and never
substitutes for content identity.

**Consumes:** `giwri-definition`'s `Capture`/`CapturePattern` scope algebra and
`CaptureWarning` surface; `giwri-domain`'s `TreeRecord`/`TreeEntry`/`RecordId`;
`giwri-store`'s `ContentStore::preserve`/`preserve_tree`, `Preserved`, and
`RecordRegistry` transactions; `giwri-engine`'s shared canonical record-body frame.

**Unblocks:** S16 (`giwri capture` CLI), S17 (Publish), project-state lineage.

**Does not implement:** Publish, Chronicle/Quill project-state lineage,
incremental capture, capture hooks, a Capture CLI command, submodule/LFS
provenance.

## 1. Tests first

- [x] `capture_walk`: determinism across two walks of one root; two distinct
      roots with identical content converge to one `TreeDigest`; executable-bit
      fidelity; symlink fidelity including a link pointing outside the root;
      unreadable entry and unrepresentable entry become typed errors; a
      non-UTF-8 or unnameable entry is refused rather than skipped.
- [x] boundary: omitted `[capture]`, explicit `include = []`, include+exclude
      refinement, useless narrowing surfaced as a warning and never a rejection;
      `.giwri`/`.git` excluded even when configuration attempts to list them
      (the definition layer's rejection is consumed, not duplicated).
- [x] `git_provenance`: present and readable, absent `.git`, unavailable `git`
      program, detached state, dirty summary.
- [x] `capture`: pinned canonical record body; two Captures over one tree give
      distinct observations and one `TreeDigest`; Preserve-before-Record under
      an interrupted registry barrier; standalone Capture reaches no
      GraphInstance/Activation/Waking.

## 2. Shared authority envelope

- [x] Move the canonical JCS encoding of `AuthorityContext` into
      `giwri-definition::authority_envelope`, so the Capture body and the
      history-authority bodies share one canonicalization rather than two.
- [x] Point `giwri-history`'s writer and its keyword vocabulary at it.

## 3. Implementation

- [x] `DigestDomain::Capture` (`giwri:v1:capture`).
- [x] `crates/giwri-engine/src/capture_walk.rs`: the boundary decision and the
      deterministic bottom-up walk that Preserves as it goes.
- [x] `crates/giwri-engine/src/git_provenance.rs`: the optional Git observation.
- [x] `crates/giwri-engine/src/capture.rs`: `CaptureRecord`, `CaptureOutcome`, and
      the `capture` operation composing Preserve then Record.

## 4. Validation

- [x] `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`,
      `cargo fmt --all --check`, pedantic Clippy with warnings denied,
      `cargo test --workspace`, `scripts/coverage.sh`.
