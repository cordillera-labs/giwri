# Plan: gap-closing review fixes at the train top

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Repair the confirmed defects from the 2026-09-04 gap-closing review of `agent/unconfined-helper-refusal` (a3077c0 vs 45476608f2): the fallback-acquisition rollback gap, lost settlement residue, the unimplemented ownership-preservation refusal that §2.4 of the portable-tree document already requires, the abandoned provider reader thread, the fail-open drop-in scan, and the `why boundary` diagnostic omissions — plus the cheap mechanical minors, in three conflict-free slices dispatched to subagents and gate-verified once at the train top.
**Consumes:** `.code-review/final-report.md` (2026-09-04, 43 validated findings).
**Does not implement:** the publish/anchored-walk/CLI module decompositions (DEFERRED), the materialization-cache anchoring pass (DEFERRED), `test_item` closure sibling (DEFERRED), vocabulary renames (BCAW-M2/M3, PMA-M12, ERRP-M2, CCD-M7), `WakingAdmissions` eviction (scaling note only).

## Decision recorded here

**ASD-S1 resolution:** the cross-identity replacement case is not a design gap; `docs/portable-tree-and-effect-semantics.md:100` already rules that publishing over a node the process does not own is a recorded refusal, never a `chown`. Preservation-first replacement necessarily creates a new inode owned by the publisher, so the only way to honour "ownership is never touched" is to refuse before displacing when the found node's `st_uid` is not this process's euid (root not exempted). The replacement's gid is restored to the found node's `st_gid` by `fchown` on the staged node before the rename where the process belongs to that group (an owner may set a file's group to any group it belongs to — preserving, not exercising authority); otherwise refusal. Under this rule every preserved setuid/setgid bit names the identity it always named, so the §2.4 "asymmetry" paragraph and the wrong "could not write the destination" sentence are replaced by the constructive statement.

## Slice A — publish and acquisition (`giwri-engine`, Opus)

1. Tests first:
   - [x] `name_acquisition.rs`: mock whose `identity()` succeeds at the contested name and fails at the private name after the rename; assert the occupant is restored at `contested` and a clean refusal is returned; second variant where the restore rename is also refused → "retained at" refusal (BCAW-F1).
   - [x] `publish_mutation.rs`/`publish.rs`: one `settle()` entry driven to `unresolved` and another to residue in the same `Apply::run`; assert the `Ambiguous` outcome reports both (PMA-F1).
   - [x] Ownership rule: through the stat/`Mutations` seam, a found file whose `st_uid` ≠ euid → refusal at the recorded path with nothing displaced; a found file whose `st_gid` differs but is a group the process belongs to → gid preserved on the placed node; a gid the process cannot set → refusal, nothing displaced (ASD-S1).
2. Implementation:
   - [x] BCAW-F1 restore/retain arm replacing the `?`.
   - [x] BCAW-F2: state the placeholder-removal exception in `acquire`'s contract instead of pretending to clear it.
   - [x] PMA-F1: `displaced: std::mem::take(&mut self.residue)` on the `Unestablished` settle path.
   - [x] ASD-S1 ownership refusal + gid restoration at the `access_bits` read, before `displace`; rewrite the `publish_mutation.rs` setuid comment; replace §2.4's asymmetry paragraph and delete the wrong sentence; keep line 100.
   - [x] PMA-M5 drop `mode` from `reach()`; PMA-M10 drop `ops` from `sweep()`; PMA-M3 `const _` assertions tying `PublicationMode::ALL` and the `node_state_of` array to variant counts; PMA-M11 rename `is` → `is_directory` in the test double.
3. - [x] `cargo fmt`, pedantic clippy `-D warnings` for `giwri-engine`, `cargo test -p giwri-engine`; `cargo clean`.

## Slice B — CLI diagnostics and plans (`giwri-cli`, `giwri-definition`, Sonnet)

1. Tests first:
   - [x] `why_boundary_states_every_transition_fact_on_both_surfaces` gains the `unresolved` needle (CCD-F1).
   - [x] `why_boundary_truthfully_explains_an_ambiguous_publish_recorded_without_detail` asserts `ambiguous` and `guidance` (CCD-F2/M1).
   - [x] `a_base_that_does_not_resolve_is_refused_before_the_destination` asserts the rendered message names `--base` (PMA-F2).
   - [x] `boundary_summon_execution.rs` second-run `vigil-report` assertion (CCD-M9).
2. Implementation:
   - [x] CCD-F1 render `unresolved`; CCD-F2/M1 `guidance: ambiguous.then(..)`; PMA-F2 labelled `resolve`.
   - [x] CCD-M2 `project_root`/`root` → `anchored`; CCD-M6 `find_map`; CCD-M3 `Engine::boundary_authority`; CCD-M5 shared failed-crossing constructor; CCD-M4 `BoundaryProgress::NONE`.
   - [x] PMA-M8 `payload_of` helper; PMA-M14 rename `it`; PMA-M15 hoist the template location string.
   - [x] APLN-F1/F2: tick the two stale checklist items (PR #66 was published with its summary; no worktree holds a `target/`), each with a one-line note.
3. - [x] `cargo fmt`, pedantic clippy `-D warnings` for `giwri-cli` and `giwri-definition`, `cargo test -p giwri-cli -p giwri-definition`; `cargo clean`.

## Slice C — provider transport, records, deferrals (Opus)

1. Tests first:
   - [x] `hermetic_store_tooling.rs`: the escaped-descendant specimen additionally asserts the reader thread has exited within grace + poll interval (HPRC-S1).
   - [x] `hermetic_store_resolution.rs`: a per-entry `read_dir` error surfaces as `CONFIGURATION_UNREADABLE` (HPRC-F1), via the existing seam or a fixture.
2. Implementation:
   - [x] HPRC-S1 non-blocking pipe + `poll` loop with a give-up flag set once the grace has passed; the reader closes its own descriptor and exits; DEFERRED entry "Bounding the transport against a descendant that leaves the process group" updated to say the thread is now bounded too.
   - [x] HPRC-F1 `collect::<Result<_, _>>()`; HPRC-M1 collapse the two whitespace runs.
   - [x] BCAW-M6 `leaf()` doc; BCAW-M5 `string_array` helper beside `path_array`; BCAW-M8 named `Evidence` struct for `record_disposition`; ERRP-M1 shared git baseline settings; BCAW-F3 depth note in `remove_tree`'s doc.
   - [x] DEFERRED.md entries: materialization-cache expanded-entry anchoring (BCAW-S1, pre-existing); `test_item` closed-body sibling (PMA-M2); fold PMA-M1, BCAW-M4, CCD-M10 into the existing decomposition entries; ASD-S2 documented as path-based in `packaging-and-host-integration.md`. FUTURE_SCALING_CONCERNS.md: `WakingAdmissions` growth with its trigger (ERRP-F1).
3. - [x] `cargo fmt`, pedantic clippy `-D warnings` for `giwri-engine`, `cargo test -p giwri-engine`; `cargo clean`.

## Coordinator

- [x] Merge the three slice branches onto the train top, resolving DEFERRED.md/doc overlaps by hand.
- [x] Full gate at the train top: `scripts/architecture-check.sh`, `cargo fmt --check`, workspace pedantic clippy `-D warnings`, full workspace tests, `scripts/coverage.sh`; fix failures.
- [x] Push; `cargo clean`; remove slice worktrees.
- [x] Coordinator follow-through after merge inspection: the ownership rule extended to `place_directory` (a directory displacing another user's node is refused the same way; a group the publisher may set is carried onto the made directory), the `drain` fcntl comment corrected, the posix `user` feature documented, and a timing-dependent test loop made deterministic for the line gate.
