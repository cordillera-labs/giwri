# Plan: preflight — verifying the OS-boundary plan against the tree it will run on

**Date:** 2026-09-08
**Status:** Complete
**Scope:** A verification pass, not an implementation step. `agent-plans/2026-09-08-os-boundary-crate.md` asserts a large number of present-tense facts about the repository — file paths, symbol names, `file:line` citations, constant values and counts — and its own review history records that two consecutive rounds found such assertions had gone stale between the writing and the reading. This record checks every one of them against the tree the plan is about to be executed on, so that a discrepancy is caught before it becomes a wrong edit rather than after.

**Snapshot:** `a6b3ed0` (`origin/main`, PR #97), worktree `/home/sonic/Projects/Alex/giwri-threshold`, branch `feat/os-boundary-crate`.

## Method

Each claim was re-derived from the tree rather than read back from the plan. Line citations were checked by printing the cited line, not by searching for the symbol and assuming the number followed. Counts were recomputed from a fresh enumeration and the production/test split was taken from each file's first `mod tests` line, which is the same cut the plan's own withdrawn density measurement used.

## Claims that held

| claim | where the plan says it | verified |
| --- | --- | --- |
| `spawn_past_transient_busy` at `supervision.rs:115` | Why table | yes, exact |
| `Supervised::terminate_group` at `supervision.rs:300` | Why table | yes, exact |
| `exited` at `supervision.rs:346` | Why table | yes, exact |
| `settle`'s inline group kill at `supervision.rs:452` | Why table, N2, phase 3 | yes, exact — `let _ = kill(Pid::from_raw(-group), Signal::SIGKILL);` |
| `start_telling` welds leadership at `supervision.rs:165` | N4 | yes, exact — `command.process_group(0);` |
| `spawn_through_busy` at `hermetic_store_tooling.rs:805` | Why table | yes, exact |
| `exited` at `hermetic_store_tooling.rs:1055` | Why table | yes, exact |
| `terminate_group` at `hermetic_store_tooling.rs:1082` | Why table | yes, exact |
| `BUSY_ATTEMPTS = 125`, `BUSY_INTERVAL = 4 ms`, `BUSY_GRACE = 500 ms` | phase 2 | yes — `supervision.rs:52-53`, `hermetic_store_tooling.rs:653`; 125 × 4 ms = 500 ms, the equality the fold's F1 restated |
| helper payload launch already goes through the primitive at `:922` | phase 3, F11 | yes, exact |
| `unsandboxed.rs:121` constructs a `Command` and reaches `Supervised::start` | phase 3, N6 | yes — construction at `:121`, `Supervised::start` at `:141` |
| `linux_namespaces.rs:121` constructs a `Command` and reaches `Supervised::start_telling` | phase 3, N6 | yes — construction at `:121`, `Supervised::start_telling` at `:134` |
| two `pub(crate)` start entry points, not one | phase 3 | yes — `start` at `:143`, `start_telling` at `:158`; no other caller of either outside `supervision.rs` |
| `scripts/portable-check.sh:21` cross-compiles `giwri-sandbox` | phase 2 | yes, exact — `cargo check -p giwri-sandbox --target "${TARGET}"` |
| `scripts/portable-check.sh:7` states blake3's pure backend off Linux | Why | yes, exact |
| `crates/giwri-domain/Cargo.toml:22-23` selects that backend | Why | yes, exact |
| `scripts/dylint.sh:38` runs `--all-targets` | phase 4 | yes, exact — `cargo dylint --all -- --workspace --all-targets` |
| `docs/engineering-rules.md:17` prefers a ratchet | phase 4 | yes, exact |
| `docs/execution-sandbox-isolation.md:86` records the two per-backend end mechanisms | Non-goals, phase 5 | yes — the wall-clock row of the ceiling table, naming `kill(-1)` from the namespace's PID 1 and `kill(-pgid)` unsandboxed, and the `SandboxKind` dependence |
| `DEFERRED.md:360` — TOCTOU entry, `Status: Pending` | Why, `Does not implement` | yes, exact |
| `scripts/duplication-baseline.json` still records `2026-09-07` | Why | yes |
| eleven `.status()` calls on `NixStatus` in `hermetic_store_tooling.rs` | Non-goals | yes, exactly eleven — `:1274, 1280, 1435, 1468, 1518, 1572, 1619, 1689, 1768, 1831, 1847` |
| 22 test call sites start a `Command` | phase 4 | yes, exactly 22 — 13 in `tests/` targets, 9 in in-source `#[cfg(test)]` modules; enumerated below |
| the `/bin/true` capability probe at `resource_ceiling_mechanisms.rs:1300` | phase 4 | yes, exact |
| the `#95` regression test exists and is named as the plan names it | phase 3 | yes — `supervision.rs:508`, `a_child_is_still_a_zombie_when_settle_is_asked_to_signal_its_group` |
| `giwri-domain` carries no `std::fs`/`io`/`process`/`net` and three dependencies | Why | yes |
| `lints/giwri_lints` is its own workspace, excluded from `Cargo.toml`'s members, five declared lints | phase 4 | yes — `Cargo.toml:17`, `lints/giwri_lints/src/lib.rs` declares five |

## Discrepancies

Three, all of them citation-level; none changes what any checklist item should do.

**P1 — the helper's stage-2 re-exec is cited one line short at its start.** The plan says `giwri-sandbox-helper.rs:253-259`. The statement actually spans `:252-260`: `let mut stage_two = at(` at `:252`, `Command::new(executable)` at `:254`, and the bare `.spawn(),` at `:259`. The cited range does contain the `Command` construction and the `.spawn()`, so it identifies the right code; only the opening line is off. **Corrected in the plan to `:252-260`.**

**P2 — the round-1 fold's F9 row cites `portable-check.sh:24`; the line is `:21`.** Round 2's N5 already caught this and corrected the plan *body*, which says `:21` and is right. The stale number survives only in the F9 row of the round-1 fold table, which is a record of what round 1 was told and is not editable after the fact. **Left as is, recorded here** so a reader who follows the fold table rather than the body is not sent past the end of a 22-line script.

**P3 — `docs/engineering-rules.md:312-321` is the eight-point package plus its lead-in, not eight bullets.** `:312` is "At minimum, a proposed blocking rule should make clear:"; the eight bullets are `:314-321`. The range is inclusive of the sentence that introduces them, which is arguably the better citation. **Left as is.**

## Counts, recomputed

**Production `Command` start sites — five call expressions at four logical sites.** Taking "production" as before each file's first `mod tests`:

| site | what it is |
| --- | --- |
| `giwri-sandbox/src/supervision.rs:117` and `:124` | the two `command.spawn()` arms *inside* `spawn_past_transient_busy` — one mechanism, not two sites |
| `giwri-engine/src/hermetic_store_tooling.rs:808` | the `command.spawn()` inside `spawn_through_busy` |
| `giwri-sandbox/src/bin/giwri-sandbox-helper.rs:259` | the stage-2 re-exec's bare `.spawn()` — the one production start with no wait-out |
| `giwri-engine/src/git_provenance.rs:717` | the provenance `.output()` |

This matches the phase-3 migration list exactly: nothing in production starts a `Command` that the plan does not name. It is worth stating explicitly because the plan never gives the number, and the phase-3 audit item is written as a search rather than as a checklist against a known set.

`git_provenance.rs` holds three `.output()`/`.status()` calls in total (`:717`, `:778`, `:1379`), but `mod tests` begins at `:749`, so the second and third are test calls. The plan's singular phrasing — "the provenance command" — is correct.

**`process_group` calls: two, both production.** `supervision.rs:165` and `hermetic_store_tooling.rs:844`. Both are `process_group(0)`, both migrate.

**`kill` to a negated identifier: four production sites.** `supervision.rs:307` (`terminate_group`), `supervision.rs:452` (inside `settle`), `hermetic_store_tooling.rs:1090` (`terminate_group`), and `giwri-sandbox-helper.rs:983` (`kill(-1)` inside the PID namespace). The first three migrate; the fourth is the documented non-group case the plan's phase-4 item names as a counter-example. Two further occurrences are in test prose and assertion strings in `resource_ceiling_mechanisms.rs`, not calls.

**Test-target `Command` start sites: 22.**

In `tests/` targets (13): `giwri-cli/tests/boundary_summon_execution.rs:94`; `giwri-sandbox/tests/least_authority_conformance.rs:232`; `giwri-sandbox/tests/kernel_isolation.rs:524, :877`; `giwri-sandbox/tests/resource_ceiling_mechanisms.rs:143, :830, :1034, :1179, :1283, :1300, :1345`; `giwri-sandbox/tests/support/store_realization.rs:54`; `giwri-store/tests/process_death.rs:206`.

In in-source `#[cfg(test)]` modules (9): `giwri-cli/src/why_execution_command.rs:5887`; `giwri-engine/src/publish.rs:6443`; `giwri-engine/src/capture.rs:1183, :1416, :1811`; `giwri-sandbox/src/capture.rs:879, :1462`; `giwri-engine/src/git_provenance.rs:778, :1379`.

The nine-and-thirteen split matters for phase 4, which the spike already established cannot be settled by a crate-name check: a crate's own unit tests share its crate name, so the in-source nine are indistinguishable from production by that predicate, while the thirteen integration sites each compile as their own crate.

## One thing the plan does not say, found here

The plan's non-goal against a name-matching rules-check rule rests on `hermetic_store_tooling.rs`'s eleven `.status()` calls on `NixStatus` — every one of which is inside `#[cfg(test)]`. There is a twelfth, and it is **production**: `crates/giwri-engine/src/hermetic_store_resolution.rs:800`, `match answered.status()` on a `NixStatus`, at a point where `mod tests` does not begin until `:1036`.

This strengthens the plan's argument rather than changing it. A name-matching rule would fire on production code, not merely on tests, so the type-aware requirement is load-bearing for the shipped sources and not only for the suite. Carried into the lint's evidence package as a named false-positive boundary and given its own ui fixture.
