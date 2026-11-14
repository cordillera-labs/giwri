# Plan: Fast local smoke-test gate

**Date:** 2026-11-14
**Status:** In Progress
**Scope:** Add a short, explicit local GIWRI feedback tier using existing real tests, with fail-closed selection and CI job-dependency witnesses; make fast smoke the prerequisite for full test, quality, desktop, and coverage jobs.
**Consumes:** `docs/engineering-rules.md`, existing Cargo integration targets and `scripts/check.sh`.
**Does not implement:** Affected-crate incremental CI, `cargo-nextest` migration, removing duplicated full tests before branch protection is verified, any relaxation of full coverage/sandbox/security checks, or a new product semantics layer.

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

## 5. Promote the real smoke gate into CI (owner-approved extension)
- [x] Add a CI-graph witness that rejects disconnected expensive jobs, absent success guards, skipped-only smoke and silent required-quality success.
- [x] Add a real `smoke` job after `classify` and `quality-preflight`, with the same sandbox expectation and Git floor as workspace tests.
- [x] Withhold `test`, `coverage-library`, `desktop`, and `quality` until real smoke passes for code changes.
- [x] Keep `quality` visible and failing on smoke/preflight failure, and preserve the intentional docs-only bypass.
- [x] Keep the existing duplicated full suite in `quality` until branch protection can be confirmed.
- [x] Add the graph witness to both CI preflight and `scripts/check.sh`; update engineering rules.
- [ ] Observe real smoke, full-suite dependency gating, and docs-only execution on GitHub Actions.
- [ ] Record warm-run time and complete CI validation from the new graph.
