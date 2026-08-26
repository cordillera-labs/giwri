# GIWRI — Agent Guidelines

## Repository authority

Treat the current repository as authoritative for GIWRI architecture and implementation. Before changing architecture, persistence semantics, workflow-definition history, execution semantics, or terminology, read the current relevant repository documents first and reconcile changes against them rather than re-deriving the model from prior chat context.

Keep implementation, tests, and documentation consistent. Preserve the repository quality gate: 100% line and function coverage, plus the documented region threshold in `scripts/coverage.sh`. The region gate is currently 99% only because of a confirmed LLVM coverage-instrumentation artifact; do not lower it further or use that exception to excuse genuinely uncovered code, and restore 100% regions when the toolchain artifact is resolved.

## Planning

- **Always store implementation plans in `agent-plans/`** at the project root. Prefix filenames with the date in `YYYY-MM-DD` format, for example `2026-08-25-storage-validation-verification-refactor.md`.
- Every plan must begin with a title and these metadata lines:

  ```text
  # Plan: <descriptive title>

  **Date:** YYYY-MM-DD
  **Status:** Not Started | In Progress | Complete
  **Scope:** <high-level system-design summary, not merely a file list>
  ```

  Use `**Consumes:**`, `**Unblocks:**`, and `**Does not implement:**` when they materially clarify dependencies and boundaries.
- **Do not start executing a plan until the user explicitly authorizes it.** Writing or revising a plan is a proposal, not permission to implement it. After presenting the plan, wait for an explicit instruction such as “start the plan”, “execute it”, “go ahead”, or “do it” before changing implementation code or running implementation work.
- **Every implementation plan must include an implementation checklist** using `- [ ]` items grouped into numbered phases or steps.
- **Tick each checklist item immediately after completing it, before starting the next item.** Change `- [ ]` to `- [x]` as work progresses; do not batch checklist updates at the end.
- If a planned item cannot be completed and is deferred, leave it unchecked, append `_(deferred)_`, and add an entry to the project-root `DEFERRED.md` **before continuing to the next planned item**. The deferred entry must state what was deferred, why, and which plan contains the full context.
- **Use red-green TDD for implementation plans.** The first numbered implementation step must specify the tests to add first, organized by unit/behavior and covering the happy path, relevant failure modes, and invariants that must not regress. Write those tests before implementation. The final numbered implementation step must run the required validation suite and fix failures.
- For Rust changes, the final validation step must include the repository architecture checks, formatting, pedantic Clippy with warnings denied, the complete workspace test suite as appropriate, and the repository coverage gate defined by `scripts/coverage.sh`.
- Plans should state explicit non-goals when adjacent architecture is intentionally excluded. Do not silently broaden a bounded plan into neighboring schema, terminology, storage, or execution work.
- When a plan is complete, set `**Status:** Complete` only after all non-deferred checklist items and required validation are complete.

## Refactoring and shared invariants

When refactoring behavior that is intended to remain semantically unchanged, preserve the existing behavioral contract with tests before replacing the old path.

For fundamental GIWRI storage and identity invariants, prefer one canonical implementation used by all callers rather than equivalent duplicated checks. In particular, exhaustive verification should traverse and compose the same trusted storage primitives used by ordinary engine operations; it should not maintain a parallel implementation of hashing, decoding, identity construction, key matching, canonicalization, or record validation.