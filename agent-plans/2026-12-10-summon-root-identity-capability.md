# Plan: Explicit namespace-root identity for Summons

**Date:** 2026-12-10
**Status:** Implemented; live Ritual exercised, but the full implementation gate remains blocked by nested CLI test commands that cannot resolve FHS executables (`sh`, `/bin/sh`, `true`, `false`) inside their own sandboxes.
**Scope:** Add a per-Summon declaration that opts a payload into UID/GID 0 inside its isolated user namespace, preserving the existing unprivileged identity as the default and recording the effective identity.
**Does not implement:** Host-root execution, setuid helpers, broader Linux capabilities, automatic helper installation, or granting namespace-root identity to any undeclared Summon.

## 1. Add the authored capability and pin its meaning

- [x] Add `identity = "root"` to command Summons, with omission retaining the current unprivileged identity; reject it on boundary Summons and reject unknown values.
- [x] Add parser and normalized Ritual identity coverage, including omitted versus declared-root distinction.
- [x] Document the capability and its security boundary in the authored schema and execution sandbox contract.

## 2. Carry the capability through execution

- [x] Carry the declared identity through the ActivationPlan into the sandbox specification; keep test fixtures and composition transforms semantically complete.
- [x] Encode/decode the identity in the helper protocol with a protocol-version change and preserve the default for non-root Summons.
- [x] Map namespace-local UID/GID 0 to the construction identity only for an explicitly root Summon, retain capability clearing and all other confinement, and record the effective UID/GID on the Waking.

## 3. Verify and enable the blocked Ritual

- [x] Add regression coverage for default identity, explicit namespace root, malformed declarations, boundary Summons, and protocol round-tripping.
- [x] Declare root identity only on the real-Codex Summon that runs the nested GIWRI suite, if inspection confirms this is the required path.
- [x] Run formatting, the complete affected-crate test suites, targeted pedantic Clippy, and validate the real-Codex Ritual.
- [x] Refresh the root-owned host helper and run a fresh implementation Ritual invocation. Confirmed the `build_test` Waking runs as UID/GID 0 inside its Linux user namespace.
- [ ] Resolve the nested CLI test sandbox's executable layout. The latest build/test report recorded 470 passing and 181 failing CLI tests; representative failures are `sandbox unavailable (helper-missing)` for `sh`, `/bin/sh`, `true`, and `false`. The Ritual exhausted its three implementation attempts, so these failures require a fresh invocation after correcting the test runtime setup.

The changed-crate suites and targeted Clippy passed before the live invocation. The full workspace test gate was run by the Ritual but did not pass because nested CLI test processes could not resolve the executables above.
