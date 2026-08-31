# Plan: Dylint seed corpus for repository-specific lints

**Date:** 2026-08-30
**Status:** Complete
**Scope:** Add a dylint lint library to the repository carrying the initial seed corpus of GIWRI-specific lints distilled from the PR #40 multi-agent review and the corpbook ESLint corpus analysis: discarded fallible storage/effect results, and empty-string environment-variable fallbacks. Wire a repeatable local gate script and a CI step. This establishes the incident → rule → fixture loop for lints that need type information, one tier above `scripts/architecture-check.sh`.
**Consumes:** PR #40 review finding CWD-F1 (motivating incident for `discarded_storage_result`); corpbook `eslint-rules` corpus analysis (rule shapes: `no-floating-data-access`, `no-silent-catch-around-data-access`, `no-empty-string-env-fallback`, discarded-report consumption).
**Does not implement:** the storage-call-in-loop lint (conflicts with `FUTURE_SCALING_CONCERNS.md` present-scale policy without an allow-list design — recorded in `DEFERRED.md`); receiver-typed narrowing of the architecture-check VCS-verb exemption; any fix from the PR #40 triage beyond what the new lints flag on the current tree.

## Design

One dylint library crate at `lints/giwri_lints` (its own cargo workspace, pinned nightly toolchain with `rustc-dev`/`llvm-tools`), registering:

1. **`discarded_storage_result`** — flags `let _ = <expr>;` where the discarded value's type is:
   - `Result<_, giwri_store::StoreError>` (a storage/durability outcome), or
   - `Result<_, std::io::Error>` (an effectful write/read outcome), or
   - a verification report ADT (`giwri_store` verification report, `giwri-history` verification report, `giwri-lore` store audit) — a report constructed and never consulted.

   `drop(expr)` is deliberately *not* flagged: the repository already uses `drop(...)` as its explicit, documented opportunistic-discard idiom (e.g. the OCI cache sweep), and the lint targets the silent `let _ =` spelling. Sanctioned discards use `#[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]` beside a justification comment, so normal builds are unaffected and the escape hatch is greppable.

2. **`env_empty_fallback`** — flags `std::env::var(..)`/`var_os(..)` results flowing into `unwrap_or_default()` or `unwrap_or(<empty string literal>)`: absent configuration silently becomes present-and-empty.

Wiring: `[workspace.metadata.dylint]` in the root `Cargo.toml` names the library; `scripts/dylint.sh` runs it workspace-wide; the CI `quality` job gains a dylint step (self-hosted runner caches the pinned nightly after the first run); `docs/engineering-rules.md` records the gate.

## Implementation checklist

### 1. Red-first tests
- [x] Scaffold `lints/giwri_lints` with `cargo dylint new` (pinned nightly, own workspace, excluded from the root workspace).
- [x] Write UI tests first: `discarded_storage_result` fixtures for a discarded `Result<_, io::Error>`, a discarded storage-error `Result`, a discarded report value, the `cfg_attr` allow escape hatch (not flagged), a consumed result (not flagged), and a `drop(...)` discard (not flagged).
- [x] Write UI tests for `env_empty_fallback`: `unwrap_or_default`, `unwrap_or(String::new())`, `unwrap_or("".to_string())` flagged; a real fallback value and `.ok()` handling not flagged.
- [x] Confirm the UI tests fail against empty lint implementations.

### 2. Lint implementations
- [x] Implement `discarded_storage_result` as a late lint pass (type-driven on the `let _` initializer).
- [x] Implement `env_empty_fallback` as a late lint pass (method-chain walk from `unwrap_or*` receiver to an `env::var`/`var_os` call).
- [x] UI tests green under the pinned nightly.

### 3. Repository wiring
- [x] `[workspace.metadata.dylint]` in root `Cargo.toml`; exclude `lints/` from the root workspace.
- [x] `scripts/dylint.sh` running the library against the whole workspace with warnings denied.
- [x] Run against the current tree; annotate or fix every finding (deliberate CLI stdout/stderr broken-pipe discards get module-scoped `cfg_attr` allows with the convention stated; a finding that is a real defect is fixed, not allowed).
- [x] CI `quality` job step invoking `scripts/dylint.sh`.
- [x] `docs/engineering-rules.md` gains the dylint gate beside the existing local gates; `DEFERRED.md` entry for the storage-call-in-loop lint.

### 4. Validation
- [x] `scripts/architecture-check.sh`, `cargo fmt --all -- --check`, pedantic clippy with warnings denied, full workspace test suite, `scripts/coverage.sh`, and `scripts/dylint.sh` all green; fix failures.
