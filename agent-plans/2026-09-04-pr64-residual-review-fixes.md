# Plan: PR #64 residual confirmation-round review findings

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Close the three residual findings from the PR #64 round-5 review: harden the workspace `nix`/`posix` dependency-alias check in `scripts/architecture-check.sh` against fail-open paths and multiline manifest formatting, and remove the duplicated reserved-segment splitting logic in `giwri-engine`'s Publish path by routing component-level reserved-name decisions through the shared `ReservedNamePolicy` already used by Capture.

**Does not implement:** No change to the reserved-name vocabulary itself, no change to Publish's `.`/`..` lexical refusal, no change to any other architecture-check rule (module-name and VCS-verb checks are untouched), and no broader TOML-aware parsing beyond what these two manifest keys need.

## Findings addressed

1. **AGRT-M1 (Major)** — the alias-drift check only runs when both `grep -m1 '^nix = {'` and `grep -m1 '^posix = {'` match a single line; a missing declaration, or any reformatting that defeats either anchored grep, silently passes. The canonical `nix` key's own optional `package =` field is never checked, so `nix = { package = "rustix", version = "0.31" }` (redirecting the canonical key itself) passes as long as the alias also says `nix` at the same version.
2. **AGRT-F1 (Minor)** — the same `grep -m1` capture is single-line only, so a validly-formatted multiline declaration (`posix = {` on one line, `package = "nix"` and `version = "..."` on following lines) yields an empty captured line, and the field extractor then reports spurious version/package violations.
3. **PRSI-M1 (Minor)** — `refuse_unpublishable_spelling` in `crates/giwri-engine/src/publish.rs` re-implements segment-by-segment reserved-name matching against `ENGINE_RESERVED_CAPTURE_SEGMENTS` next to `ReservedNamePolicy` in `crates/giwri-engine/src/anchored_walk.rs`, which already owns this decision for Capture (`EveryDepth` + `refuses_nested`). The two must not drift.

## Phase 1 — tests first (red)

- [x] 1.1. Add `scripts/architecture-check.test.sh` fixtures (before touching `architecture-check.sh`), each proven to fail against the *current* script first where the finding says so:
  - [x] Missing canonical `nix` declaration (alias present alone) must fail loudly, naming the missing declaration.
  - [x] Missing alias `posix` declaration (canonical present alone) must fail loudly, naming the missing declaration.
  - [x] Canonical `nix` key redirected via an explicit `package = "rustix"` field must fail, even when the alias correctly names `nix` at a matching version.
  - [x] Both the canonical and alias declarations split across multiple lines (closing on a later `}`) must pass — proving the multiline parse handles both sides, not just one.
- [x] 1.2. Run `bash scripts/architecture-check.test.sh` and confirm the new fixtures fail for the expected reason against the pre-fix script (red).

## Phase 2 — architecture-check.sh fix (green)

- [x] 2.1. Replace the `grep -m1 '^nix = {'` / `grep -m1 '^posix = {'` single-line capture with an awk pass that, for each of the two keys, reads from the `key = {` line through the first line containing the closing `}` (inclusive), so a declaration is captured whole regardless of line count.
- [x] 2.2. Change the outer condition so that the check runs unconditionally once the manifest exists: treat an absent canonical or alias block as its own violation (naming which declaration is missing) rather than silently skipping validation.
- [x] 2.3. Extend the canonical-side extraction to read the canonical key's own optional `package =` field; when present, it must equal `nix` literally, and violate loudly (naming the observed redirect) when it does not.
- [x] 2.4. Keep the existing alias-package and version-equality checks, now operating on the whole-declaration text produced by 2.1.
- [x] 2.5. Run `bash scripts/architecture-check.test.sh` — all fixtures (existing and new) pass (green).

## Phase 3 — Publish reserved-segment duplication (red then green)

- [x] 3.1. Add a byte-slice entry point to `ReservedNamePolicy` in `crates/giwri-engine/src/anchored_walk.rs` (e.g. `refuses_nested_bytes(self, name: &[u8]) -> bool`), since Publish's destination is raw OS bytes and may not be valid UTF-8; have the existing `&str` `refuses_nested` delegate to it (or vice versa) so there is exactly one comparison against `ENGINE_RESERVED_CAPTURE_SEGMENTS` in the crate. Add/extend a unit test in `anchored_walk.rs`'s existing test module asserting the byte-slice entry point agrees with the `&str` one on a reserved and a non-reserved name, and handles a non-UTF-8 byte sequence without panicking (returns `false`, since no reserved name can match non-UTF-8 bytes).
- [x] 3.2. In `crates/giwri-engine/src/publish.rs`, change `refuse_unpublishable_spelling` to call `ReservedNamePolicy::EveryDepth.refuses_nested_bytes(segment)` in place of its own `ENGINE_RESERVED_CAPTURE_SEGMENTS.iter().any(...)` loop body, keeping the `.`/`..` lexical check and the surrounding refusal construction (message text, `Refusal` shape) exactly as they are. Drop the now-unused direct `ENGINE_RESERVED_CAPTURE_SEGMENTS` import from `publish.rs` if nothing else in the file uses it.
- [x] 3.3. Confirm no behavior change: the existing reserved-destination tests in `publish.rs` (and any Capture tests exercising `ReservedNamePolicy`) pass unmodified — no test file edits in this phase besides the new `anchored_walk.rs` unit test from 3.1.

## Phase 4 — validation (final step)

- [x] 4.1. `bash scripts/dylint.sh`
- [x] 4.2. `bash scripts/check.sh` (architecture checks, formatting, pedantic Clippy with warnings denied, full workspace test suite, coverage gate per `scripts/coverage.sh`); retry once if the only failures are the known ETXTBSY/git-fixture-provenance flakes; `cargo clean` first if sources changed since the last complete coverage build.
- [x] 4.3. Fix any failures surfaced by 4.1/4.2 and re-run to green.
- [x] 4.4. `cargo clean` in this worktree after the gate is green and the snapshot is made (mandatory worktree hygiene).
