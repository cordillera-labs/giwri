# Plan: Supply-chain gate and lint-corpus expansion

**Date:** 2026-08-30
**Status:** Complete
**Scope:** Mechanize the dependency-surface review findings and extend the dylint seed corpus with the two further review-derived rules, on `feat/m2.2-integration` where the lint library lives. Adds a `cargo-deny` supply-chain gate (bans, licenses, advisories, sources) with a CI step, two dylint lints (`effect_result_swallowed`, `dropped_verification_report`), and a `DEFERRED.md` entry for the one lint surfaced with nothing to catch yet.
**Consumes:** PR #40 review dependency-surface notes (ERE-M1, SHI-M1, WPV-M1 — the motivating incidents for `cargo-deny`); the corpbook ESLint corpus analysis (`no-silent-catch-around-data-access`, `require-postgrest-error-check` → the two new dylint rules).
**Does not implement:** the storage-call-in-loop lint and the SHI-S2 TOCTOU-pattern lint (both already deferred with `DEFERRED.md` entries and prerequisites); property-based testing and fuzzing (designed separately as the follow-on deliverable, per the same request).

## Design

**cargo-deny.** A root `deny.toml`: `[advisories]` fails on RustSec advisories and unmaintained crates; `[licenses]` allows exactly the license set the current graph uses (Apache-2.0 workspace) and fails on anything else; `[bans]` warns on duplicate versions and reserves a deny list; `[sources]` restricts to crates.io. A CI `quality` step installs `cargo-deny` and runs `cargo deny check`. The self-hosted runner caches the binary.

**Two dylint lints**, each citing its motivating incident:

- **`effect_result_swallowed`** — flags `.unwrap_or_default()` / `.unwrap_or(<value>)` on a `Result<_, StoreError>` or `Result<_, std::io::Error>`, and a `.ok()` on such a `Result` used in statement position. Each silently substitutes a fallback or drops the outcome for a failed storage/effect operation — the Rust form of corpbook's `no-silent-catch-around-data-access`, the swallow sibling of `discarded_storage_result` (which catches only the `let _ =` spelling). `env_empty_fallback` is the environment-variable specialization and stays; the two are disjoint because `VarError` is neither error type.
- **`dropped_verification_report`** — flags a call returning a verification report (`giwri_store::VerificationReport`, `giwri_history::HistoryVerificationReport`, `giwri_lore::StoreAudit`) used as a bare statement (`report_call();`) so its findings are computed and thrown away. Distinct from `discarded_storage_result`'s `let _ =` case, and from rustc's own `unused_must_use` (these types are not `#[must_use]`). The Rust form of corpbook's `require-postgrest-error-check`.

Sanctioned exceptions use the same greppable `#[cfg_attr(dylint_lib = "giwri_lints", allow(<lint>))]` idiom.

**Deferred lint recorded.** The `#[expect(clippy::cast_*)]`-justification-audit rule (the CDD-F2 residue) has nothing to catch in the current tree, so it is recorded in `DEFERRED.md` as a future tripwire rather than built.

## Implementation checklist

### 1. cargo-deny
- [x] Root `deny.toml` with advisories/licenses/bans/sources sections.
- [x] `cargo deny check` passes locally; widen the license allow-list to exactly what the graph needs, no wider.
- [x] CI `quality` step: install `cargo-deny`, run `cargo deny check`.

### 2. dylint rules (red-first)
- [x] UI fixtures for `effect_result_swallowed`: `unwrap_or_default`/`unwrap_or`/`.ok()`-as-statement on a storage and an io Result flagged; a real fallback consumed value, a non-effect Result, and the escape hatch not flagged.
- [x] UI fixtures for `dropped_verification_report`: a bare report-call statement flagged; a consulted report and a report bound and used not flagged.
- [x] Implement both late passes; UI tests green.
- [x] Run `scripts/dylint.sh` over the tree; fix a genuine defect, annotate a deliberate swallow with a stated justification.

### 3. Deferred entry
- [x] `DEFERRED.md`: the cast-expect-justification-audit lint, with its trigger (a `#[expect(clippy::cast_*)]` reappearing) and prerequisite.

### 4. Validation
- [x] Full gate on `feat/m2.2-integration`: architecture check, fmt, pedantic clippy, workspace tests, `scripts/coverage.sh`, `scripts/dylint.sh`, `scripts/portable-check.sh`, and `cargo deny check`.
