# Plan: PR #40 review triage — confirmed-finding fixes

**Date:** 2026-08-30
**Status:** Complete
**Scope:** Fix the confirmed findings from the PR #40 multi-agent review triage on `feat/m2-integration` and merge up the stack: helper-provenance gating for sandbox selection, canonical-decoder strictness, terminal-record authorization, canonical-JSON constructor/reader invariants, attempt-coordinate invariants, retry-ordinal exhaustion, pre-epoch time saturation, mount-order safety in the sandbox helper, non-Linux compilation of the helper crate, and the roadmap's implemented-versus-validated wording. Where a finding's whole class is mechanically detectable, add the detector beside the fix.
**Consumes:** the PR #40 review triage (session record); findings SHI-S1, DSH-F1, ERE-S1, CDD-F1, CDD-F2, CDD-F3, ERE-F1, ERE-F2, SHI-F1, SHI-F2, WPV-M3. CWD-F1 already fixed with the dylint seed corpus.
**Does not implement:** SHI-S2 (TOCTOU-hardened descriptor-based scope binding — deferred with a `DEFERRED.md` entry; a helper redesign, not a drive-by); CDD-M1 (match-exhaustive vocabulary encoders); the rejected findings ERE-F3 (false positive: `child_domain()` maps `Symlink → FileContent` by design) and WPV-M2 (the lexical exemption is the accepted #20 design).

## Design decisions

- **SHI-S1.** `InstalledHelper` gains `authenticated()`: a regular, non-symlink file owned by root and not writable by group or other. Selection policy in the CLI: a **Packaged** helper that fails authentication is a tamper indicator and refuses hard (`sandbox_helper_unauthenticated`); an **Override** helper is the operator's explicit, documented choice and proceeds with a `sandbox_helper_unconfined` machine warning; a **Development** helper likewise proceeds with the same warning, so no unconfinable helper is ever selected *silently*. Authentication happens before the probe runs. (This is deliberately warn-not-refuse for Override/Development: refusing would break the from-source workflow, and the override variable is already documented as an explicit choice; the review's stricter "cannot satisfy" reading is noted as a possible follow-up hardening.)
- **SHI-F1.** Read-only remounts move to a final pass after every bind, so a nested child's mount point can still be created through its parent's then-writable bind. A child target created inside a parent's mounted view writes into the parent's engine-constructed source, which the boundary document already owns.
- **SHI-F2.** The helper binary's Linux-only body is cfg-gated with a non-Linux stub `main` that exits with a refusal, honouring the manifest's promise that non-Linux builds compile. Mechanical detector: a CI step cross-checking `giwri-sandbox` for a non-Linux target.
- **ERE-F1/F2.** `AttemptCoordinates::after` requires a nonzero ordinal (const panic, the invariant is a programmer error); Waking decode refuses a body whose ordinal and predecessor contradict. `ReplayDecision::of` uses `checked_add`: an exhausted ordinal yields `Blocked` and `replays()` is false at `u32::MAX`. Mechanical detector: `u32::saturating_add` is the only production `saturating_add` in the workspace and is banned via `clippy.toml` `disallowed-methods` with the incident cited.
- **ERE-S1.** `record_terminal` requires the result's Waking to be admitted in this registry, and the admitted body's Activation to match the result's, before anything is preserved. The check is a local read (the Waking always precedes its result on the same executor), consistent with the read-side-refusal philosophy of the #45 multiplicity fix.
- **CDD-F1/F2/F3.** `object_of_distinct_members` panics on a duplicate name (the name states the precondition; `object` stays the fallible door). `integral()` answers `None` outside `±(2^53 − 1)`, the encoder's own exact range. `utc_millis` returns `i64::MIN` for a pre-epoch magnitude beyond `i64::MAX`.
- **DSH-F1.** The record-body scanner refuses raw control characters (U+0000–U+001F) in strings and the exact `-0` spelling; the rejection tests sweep the whole control-character class.
- **WPV-M3.** The roadmap paragraph distinguishes implemented code from validated guarantees and names the open gates (`DEFERRED.md`: resource ceilings, native AppArmor validation, power-loss validation).

## Implementation checklist

### 1. Red-first tests, then fixes, grouped by crate
- [x] `giwri-definition`: duplicate-member panic test, `integral()` range tests (both bounds, `1e20` via `parse`), then the constructor assert and checked conversion.
- [x] `giwri-domain`: pre-epoch `i64::MIN` regression test, then the `Before`-branch fix.
- [x] `giwri-history`: raw-control-character sweep and `-0` rejection tests, then the scanner fixes.
- [x] `giwri-engine`: `after(0, ..)` panic test and decode refusal test; `replays()`-false-at-`u32::MAX` test; two-distinct-results→`record_terminal`-refusal tests (absent Waking, mismatched Activation); then the coordinate, replay, and terminal-authorization fixes.
- [x] `giwri-sandbox` + `giwri-cli`: `authenticated()` unit tests (ownership, writability, symlink); CLI selection tests for the three origins (packaged-unauthenticated refuses, override/development warn); nested-scope mount-order test (kernel test where available); non-Linux stub compile; then the fixes.
- [x] `docs/roadmap.md` wording.

### 2. Mechanical detectors
- [x] `clippy.toml` `disallowed-methods` ban on `u32::saturating_add` citing ERE-F1.
- [x] CI step and `scripts/portable-check.sh` cross-check `giwri-sandbox` for a non-Linux target (`aarch64-apple-darwin`). `cargo check` does not link, and blake3 uses its pure-Rust backend off Linux (`crates/giwri-domain/Cargo.toml` per-target dependency), so no cross C toolchain is needed; the check is scoped to the sandbox crate to avoid the OCI provider's C crypto deps. The kernel integration tests are `#![cfg(target_os = "linux")]`-gated so `--all-targets` compiles them to nothing off Linux.
- [x] `DEFERRED.md` entry for SHI-S2.

### 3. Validation and propagation
- [x] Full gate on `feat/m2-integration`: architecture check, fmt, pedantic clippy, workspace tests, `scripts/coverage.sh`.
- [x] Merge up `feat/m2.1-integration` and `feat/m2.2-integration`; full gate plus `scripts/dylint.sh` on the top of the stack; push all three; reply on PR #40 with the fix inventory.
