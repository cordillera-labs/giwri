# Plan: M2 overnight autonomous run — coordination

**Date:** 2026-08-27
**Status:** Complete
**Scope:** Coordination protocol for an autonomous overnight run implementing the Milestone 2 persistence-substrate and execution foundation. This document governs orchestration (planning, dispatch, review, and landing policy); the substantive M2 implementation sequence lives in the companion plan produced in Phase A.
**Consumes:** frozen semantics on `main` at `af99149` (post-PR-#19 reconciliation).
**Unblocks:** M2 implementation slices as stacked draft PRs.
**Does not implement:** exact reuse beyond interface reservation, mapped expansion/gather, revenance, remote execution/CAS, reclamation, fault engine, Vigils, Bell Tower, GUI, lifecycle hooks, Necropolis concepts.

## Standing decisions (settled with the operator 2026-08-27)

- **Scope:** M2 core execution substrate only, per the frozen implementation sequence in `docs/storage-and-execution-view-semantics.md` §16 — not the stale roadmap M2/M3 CAS split. Roadmap reconciliation is a planning deliverable, not a doc edit tonight.
- **Git policy:** each accepted slice is committed on its own `feat/m2-<slice>` branch, pushed, and opened as a stacked draft PR so CI runs overnight. Nothing merges without the operator.
- **Topology:** pipelined dispatch with a review gate; at most 2 implementor agents in flight (prefer 1 unless two slices are genuinely independent), each in an isolated worktree — kept low to conserve the usage window across the night. Opus for design-sensitive slices (CAS, RecordRegistry, durability ordering, Waking lifecycle, execution views); Sonnet for mechanical slices (fixtures, CLI plumbing, path-scope validation, JSON output).
- **Review gate (every slice, no exceptions):** coordinator semantic review of the full diff against the authoritative docs, then `scripts/architecture-check.sh`, `cargo fmt --check`, pedantic Clippy with warnings denied, complete workspace test suite, and `scripts/coverage.sh`. Rework returns to the originating agent with specific findings; acceptance requires a clean gate.
- **TDD:** every implementation slice starts red — tests specified and written before implementation, covering happy path, failure modes, and invariants that must not regress.
- **Judgment-call bias (operator directive):** GIWRI is intended for highly parallel, decentralized operation. Any design judgment made overnight must favor that posture: no global locks or singleton coordinators where per-continuation coordination suffices, no last-writer-wins collapse, identities and records must merge idempotently across replicas (UUIDv7 observation identities, content addressing), divergence is valid preserved state reconciled explicitly, and local crash recovery must not assume it is the only actor.
- **Contradiction policy:** if implementation evidence reveals a genuine contradiction in the frozen architecture, the affected slice stops with the smallest exact contradiction documented for the operator; no free-form architecture passes overnight.
- **Deferrals:** anything punted mid-slice gets a `DEFERRED.md` entry before the next slice item proceeds, per repository rules.

## Implementation checklist

### Phase A: detailed M2 implementation plan

- [x] 1. Dispatch Opus planner agent with the M2 planning brief; deliverable is `agent-plans/2026-08-27-m2-implementation-plan.md` (current-state audit, reconciled M2 boundary, dependency-ordered slices, storage/history-migration/capture/executor/recovery/CLI plans, isolation decision, test matrix, risk ledger, roadmap corrections, first PR).
- [x] 2. Coordinator review of the plan against the frozen docs; iterate with the planner until the slice decomposition is sound and each slice is dispatchable.

### Phase B: pipelined implementation

- [x] 3. Dispatch slices in dependency order per the Phase A plan, ≤2 in flight, worktree-isolated, model per slice profile. _(S0–S5, S8, S10, S11 dispatched and landed; S6, S12 resumed after the 5-hour usage-window reset at 6:20; S7, S9, S13–S17 remain)_
- [x] 4. Review each returning slice through the full gate; rework or accept. _(Rework rounds: S1 convergence-path durability barrier; S2 canonical-encoding check + absence/unavailability doc fix. Coordinator-authored fixes: S1 ancestor-directory barrier from S5's fsync analysis; integration merge conflict repair.)_
- [x] 5. Land each accepted slice: commit, push, draft PR. _(PRs #20 S0, #21 S3, #22 S8, #23 S1, #24 S11 spike report, #25 S4, #26 S2, #27 S5, #28 S10 — CI green on all. Wave-1 PRs base main; later PRs base `feat/m2-integration`.)_
- [x] 6. Keep `DEFERRED.md` and plan statuses current as slices complete or defer. _(Closing docs slice PR #39 reconciled roadmap/technical-spec/sandbox docs, closed landed DEFERRED entries, honestly narrowed tether/fork entries, set the implementation plan Complete.)_

### Run events

- **Usage-window interruption:** S6 and S12 were terminated mid-slice when the 5-hour session limit hit (reset 6:20am); both resumed from preserved worktrees at 07:36.
- **Disk exhaustion:** the host filesystem hit 100% mid-gate; freed ~13G by deleting completed agents' `target/` directories; later briefs include `cargo clean`.
- **Sandbox host constraint:** Ubuntu's `apparmor_restrict_unprivileged_userns=1` blocks native unprivileged userns validation (see Operator decisions above).

### Operator decisions queued for morning

- **Sandbox host configuration (from S11):** this host sets `kernel.apparmor_restrict_unprivileged_userns=1` (Ubuntu default), so unprivileged user namespaces get no capabilities — `uid_map` writes fail EPERM and the native re-exec composition cannot be validated unprivileged as-is. The spike proceeds with container-based mechanism evidence. Options for the operator: (a) reversibly `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` to allow native validation; (b) the likely production answer on Ubuntu-family hosts — ship a GIWRI AppArmor profile for `giwri-sandbox-helper` mirroring Ubuntu's `bwrap-userns-restrict`. The coordinator declined to change host security settings overnight.

### Phase C: wrap-up

- [x] 7. Final report delivered in-session. Twenty PRs: #20–#39 slices + #40 umbrella (feat/m2-integration → main). Recommended flow: review slice PRs, merge #40. Known gaps flagged: resource-ceiling seam unpopulated (wall-clock timeout is the only enforced ceiling), tier-3 power-loss validation deferred (needs root), sandbox native validation blocked by AppArmor pending operator decision, S5 residue verified-on-promise only.
