# Plan: Fast local smoke-test gate

**Date:** 2026-11-14
**Status:** In Progress
**Scope:** Add a short, explicit local GIWRI feedback tier using existing real tests, with a fail-closed selection witness.
**Consumes:** `docs/engineering-rules.md`, existing Cargo integration targets and `scripts/check.sh`.
**Does not implement:** Affected-crate incremental CI, `cargo-nextest` migration, any relaxation of full coverage/sandbox/security checks, or a new product semantics layer.

## 1. Red/green witness first
- [x] Add a mocked-Cargo witness for the intentional five-target selection.
- [x] Prove it rejects zero matched tests, ignored-only execution, malformed results, and Cargo failures before implementing the runner.
- [x] Observe the witness fail when `smoke.sh` is absent, then pass with the implementation.

## 2. Local smoke runner
- [x] Select grammar admission/refusal, durable-registry reopen, real CLI Capture/Publish, mixed-outcome reporting, and durable `why`.
- [x] Run tests with `--locked --all-features` and exact filters where needed.
- [x] Fail loudly on missing tests and print per-target and total runtime.

## 3. Retain existing authority
- [x] Add the selection witness to CI preflight and `scripts/check.sh` without running a duplicate smoke pass in the full gate.
- [x] Document the optional nature, warm-build target, and unchanged full validation contract.

## 4. Validation
- [x] Pass `bash -n` for both scripts and run the adversarial shell witness.
- [ ] Execute the real Cargo smoke targets and record warm timings on a Rust-capable checkout.
- [ ] Validate the complete repository CI gates, including the coverage threshold and desktop satellite.
