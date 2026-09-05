# Plan: train-top wave T3 — governance script hardening

**Date:** 2026-09-04
**Status:** Complete
**Scope:** Resolve confirmed review findings against `scripts/architecture-check.sh` and
`scripts/duplication-judge.py`/`scripts/duplication.sh`, all from PR review rounds
pr64-r6, pr65-r4, pr66-r4, pr67-r4, pr68-r4, pr69-r4. Two independent script-tooling
defect families:

1. The bash/awk Cargo.toml alias parser (`block()` in `architecture-check.sh`) is
   replaced with a stdlib-`tomllib` Python script (`scripts/alias-check.py`) that is
   TOML-table-scoped, whitespace-insensitive, comment-safe, and additionally checks
   that neither the canonical `nix` nor its `posix` alias pins a non-crates.io source
   (`git`/`path`/`branch`/`tag`/`rev`/`registry`).
2. `scripts/duplication-judge.py`'s brace-counting scope detector is not
   Rust-lexically aware (strings/chars/comments/raw strings), multiline `#[cfg(`
   attributes are invisible to it, overlapping/nested test regions are
   double-subtracted from the production denominator, and the ceiling accepts
   non-finite values. `scripts/duplication.sh` also invokes jscpd with a report-root
   path that does not match `SOURCE_ROOT`, letting test clones leak into the
   production duplication count.

**Does not implement:** any Rust source change; any change to the sandbox helper or
execution semantics; the DAC/ARCH findings about descriptor-anchored capture (out of
scope for this scripts-only wave — those are Rust findings from a different wave).

## Implementation checklist

### 1. Alias drift check → Python tomllib
- [x] Read `scripts/architecture-check.sh`, `scripts/architecture-check.test.sh`,
      and the real `Cargo.toml` `[workspace.dependencies]` block to confirm current
      behavior and message text contributors depend on.
- [x] Write `scripts/alias-check.py` (stdlib `tomllib` only): validates
      `[workspace.dependencies].nix` and `.posix`, package resolution, version
      equality, and absence of `git`/`path`/`branch`/`tag`/`rev`/`registry` keys on
      either declaration.
- [x] Replace the `block()`/`field()` section of `scripts/architecture-check.sh`
      with an invocation of the new script.
- [x] Adapt existing alias fixtures in `scripts/architecture-check.test.sh`
      (indentation/multiline cases stop being meaningful under a real TOML parser,
      but the pass/fail outcomes they assert must still hold) and add: indented
      declarations, braces-in-comment, same-named keys in an unrelated table,
      git/path/registry selectors on each declaration, missing-table.
- [x] Confirm no new prose uses the banned VCS verb.

### 2. Duplication judge hardening
- [x] Verify current state of `scripts/duplication-judge.py` against each finding
      before changing anything (cfg `any()`/`not()` evaluation and NaN-baseline
      validation were already fixed in an earlier wave — confirm, don't redo).
- [x] Add a lexical pre-pass that blanks comments, string/char literal bodies, and
      raw-string bodies (preserving line/column structure) before brace scanning in
      `scope_end` and before `cfg_predicate`/gate detection.
- [x] Track multiline `#[cfg(` attributes across lines (preserving the attribute's
      start line for region reporting).
- [x] Normalize (merge overlapping/adjacent) test-region spans before subtracting
      them in `production_denominator`.
- [x] Fix `scripts/duplication.sh`'s jscpd invocation / report-path handling so
      report names resolve against the same root as `SOURCE_ROOT`.
- [x] Require `CEILING` to be finite and non-negative in
      `scripts/duplication-judge.py`.
- [x] Add regression fixtures to `scripts/duplication.test.sh` for each of the
      above (brace-in-string in a test module, brace-in-comment, raw string with
      braces, multiline inline module gate, multiline separately-declared module
      gate, nested `#[cfg(test)] mod`, prefixed report paths, NaN/Infinity/negative
      ceiling).
- [x] Run `bash scripts/duplication.sh` on the real tree; re-record the baseline
      with `--update` only if the corrected measurement is a genuine correction,
      and justify it in the final report.

### 3. Small items
- [x] Confirm `.gitignore` covers `__pycache__` and no `.pyc` is tracked.
- [x] Sweep `architecture-check.sh` for other line-oriented structured-format
      parsing; report (do not rewrite) anything found beyond the alias check.

### 4. Validation
- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh` (architecture-check tests, architecture-check,
      duplication tests, duplication gate, fmt, clippy, coverage)
- [x] `cargo clean`
