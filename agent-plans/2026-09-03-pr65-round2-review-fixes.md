# Plan: Resolve the PR #65 round-2 review findings

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Closes the trust boundary between a Captured project and the engine that observes it. Git provenance stops executing repository-selected programs; a Capture binds its configuration, substrate, and provenance to one held root descriptor instead of re-resolving a pathname at each stage; the boundary-terminal recorder validates the pair it makes durable the way its input-conflict sibling already does; the shared record path codec becomes reversible over raw OS bytes under the canonical-JSON one-spelling law; sandbox necessity is derived from the Summons an invocation can actually reach; and the awaken path reads `giwri.toml` exactly once, seeding its warnings before anything can fail.

**Consumes:** the PR #64 fix wave on `agent/descriptor-anchored-walk` (descriptor-anchored capture walk, `UnusableSource`, narrowed `giwri-engine` re-exports, the alias version-drift check in `scripts/architecture-check.sh`).

**Does not implement:** the file-valued Capture *slot* (still deferred), any change to a frozen record family's byte encoding, and any widening of the Publish or Capture authored surface.

## Findings addressed

| Id | Severity | Verdict |
| --- | --- | --- |
| AIP-S1 | Critical | Confirmed, reproduced |
| DAC-S1 | Major | Confirmed |
| BSE-F1 | Major | Confirmed |
| BSE-F2 | Major | Confirmed |
| RRR-F1 / RRR-M1 | Major | Confirmed |
| DAC-M1 | Major | Confirmed |
| AIP-M1 | Minor | Confirmed |
| CCI-F2 / CCI-M2 | Minor | CCI-F2 confirmed; CCI-M2 partly stale (the duplicate *warning* was already fixed on this branch; the duplicate *read* remains) |
| AIP-M2 / RRR-M2 | Minor | Addressed down-stack at PR #64 by the architecture-check alias version-drift rule |

The `PublishAttempt` and boundary-failure record families are new on this branch and are not frozen, so changing the bytes their path members are written in is permitted here and needs no schema-version step.

## 1. Tests first (red)

- [x] `git_provenance.rs`: a fixture repository whose checked-in `.gitattributes` selects a filter driver whose local `clean` writes a sentinel file; assert an observation completes and the sentinel never appears. Cover the `.git/info/attributes` spelling of the same attack in the same test.
- [x] `git_provenance.rs`: a `git` whose reported version predates attribute-source support yields absent provenance rather than an unprotected observation; an unparseable version does the same.
- [x] `capture.rs` / `capture_walk.rs`: a Capture whose root descriptor stops naming the supplied pathname between stages is refused rather than recorded.
- [x] `boundary_failure.rs`: `record_boundary_terminal` refuses a detail and a disposition that name different Activations, and refuses a crossing/disposition pair the semantics do not admit; the admitted pairs still record.
- [x] `record_encoding.rs`: round-trip of a path holding invalid UTF-8, of two distinct paths whose lossy spellings collapse, and refusal of a non-canonical escape.
- [x] `scheduler.rs`: the reachable set from a selection excludes an unselected entry's branch.
- [x] `awaken_command.rs`: a boundary-only selection in a Ritual that also declares an ordinary command runs with no sandbox selected; the capture warnings survive a sandbox-selection failure and appear exactly once on success.
- [x] `symlink_paths.rs`: the `..` escape scenario writes only inside test-owned directories.

## 2. AIP-S1 — no repository-provided program runs during provenance

- [x] Ask every Git question with the repository's own empty tree as the attribute source, so no path acquires a `filter` attribute and no clean, smudge, or process driver is selected at all.
- [x] Resolve that empty tree per repository (object format varies) and refuse provenance when it cannot be resolved.
- [x] Gate on the Git version that honours an attribute source; below it provenance is absent, which this module already treats as an ordinary answer.
- [x] Ask the status question with optional locks disabled, so the observation truly does not write the observed repository's index.
- [x] Rewrite the module's sanitization commentary to say what is now closed and what remains.

## 3. DAC-S1 — one held root descriptor per Capture

- [x] Open the project root once, before the configuration is read, and identity-check it (device and inode) around every stage that still needs a pathname.
- [x] Read `giwri.toml` through the held descriptor.
- [x] Refuse the Capture when the pathname stops naming the held root at any stage.

## 4. BSE-F1 — sandbox necessity from the reachable Summons

- [x] Expose the traversal's own selection resolution and edge closure as the reachable set.
- [x] Decide sandbox necessity from that set rather than from every declared Summon.

## 5. BSE-F2 — validate the boundary terminal pair

- [x] A dedicated error naming divergent activation and an inadmissible crossing/disposition pair.
- [x] `record_boundary_terminal` rejects both before anything is preserved.

## 6. RRR-F1 / RRR-M1 — a reversible canonical path spelling

- [x] Encode the raw OS bytes in one deterministic textual form; decode back through `OsStringExt::from_vec`.
- [x] Refuse a non-canonical spelling on decode, so one path has exactly one valid encoding.

## 7. DAC-M1 — test-owned directories only

- [x] Restructure the `..` escape fixture around one parent temporary directory holding both named children.

## 8. AIP-M1 — one source of truth for each vocabulary

- [x] Derive the public tables from the exhaustive keyword functions and drop the agreement test.

## 9. CCI-F2 / CCI-M2 — one owned configuration read on the awaken path

- [x] `awaken_command::run` reads and parses `giwri.toml` once and seeds the capture warnings before a sandbox is selected.
- [x] Admission consumes that configuration rather than re-reading it.

## 10. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh`
- [x] `cargo clean`
