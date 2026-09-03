# Plan: Refuse an unconfined sandbox helper on the default path (BSIE-S1)

**Date:** 2026-09-03
**Status:** Complete
**Scope:** Close the contradiction between `awaken`'s helper-selection policy and the refusal-not-degradation law of `docs/execution-sandbox-isolation.md`. Today an Override or Development helper the host will not confine is warned about and then used, so the default (non-`--unsandboxed`) path can run a payload with no kernel boundary while the durable evidence still records `SandboxKind::LinuxNamespaces`. After this slice, no unconfined helper ever runs a payload on the default path: a Packaged one still refuses as a tamper indicator, and an Override or Development one refuses with its own honest error kind whose locus is `--unsandboxed` — the operator's remedy being an explicitly chosen, truthfully recorded unsandboxed run, or a helper the host actually confines.

**Consumes:** `DEFERRED.md` entry "Unconfined helper classification contradiction" (PR #65 BSIE-S1); `docs/execution-sandbox-isolation.md`'s refusal-not-degradation statement; `giwri_sandbox::LinuxNamespaceSandbox::confined`'s existing trust verdict.

**Unblocks:** A durable sandbox-kind claim that is true by construction on the default path.

**Does not implement:** Any change to `--unsandboxed` behavior, to `giwri-sandbox`'s own trust policy, to `HelperTrust`/`HelperOrigin`, to the shadowed-helper warning, or to the probe's classification of non-`HelperUnconfined` unavailability. The deprecated flag's own retirement stays where `DEFERRED.md` already has it.

## 1. Tests first (red)

- [x] `crates/giwri-cli/src/exec_error.rs`: extend the stable-rendering table with the new `ExecErrorKind::SandboxHelperUnconfined { origin, path, diagnosis }` and its exact rendered message; add it to the scan asserting no operator-facing string recommends the deprecated flag.
- [x] `crates/giwri-cli/src/error_code.rs`: extend the code table test with the new variant's stable code.
- [x] `crates/giwri-cli/src/awaken_command.rs`: rewrite `an_unconfinable_helper_is_refused_when_packaged_and_warned_otherwise` into `an_unconfinable_helper_is_always_refused_whatever_its_origin` — Packaged still refuses as `sandbox_helper_unauthenticated`; Override and Development now refuse as `sandbox_helper_unconfined`, with the locus `--unsandboxed`, a message naming the origin, the path, and the library's diagnosis, and no warning appended.
- [x] `crates/giwri-cli/src/awaken_command.rs`: strengthen `without_unsandboxed_a_run_is_either_isolated_or_refused` so it also states that the composition never selects a helper the host will not confine.
- [x] `crates/giwri-cli/src/sandbox_warning_report.rs`: drop the retired `unconfined_helper_warning` test coverage along with the function it covers (step 2).
- [x] Run the affected unit tests and observe them fail for the stated reasons. _(Observed as a compile-time red: the tests name `ExecErrorKind::SandboxHelperUnconfined`, which did not exist, and the rewritten selection tests assert a refusal the old warn-and-run path could not produce.)_

## 2. Implementation (green)

- [x] Add `ExecErrorKind::SandboxHelperUnconfined { origin: String, path: String, diagnosis: String }` with its `Display` arm, in the house voice, stating why this is not the tamper case and what the operator does about it.
- [x] Map it to the stable code `sandbox_helper_unconfined` in `error_code.rs`.
- [x] In `select_resolved_sandbox`, turn the Override/Development `HelperUnconfined` arm into a located refusal at `--unsandboxed`; keep the Packaged tamper refusal and the non-`HelperUnconfined` fall-through to `unconfined_at` plus the probe.
- [x] Rewrite the decision-point comment so it states the new law rather than the old warn-and-run one.
- [x] Remove the now-dead `unconfined_helper_warning` and the warning-code constant it used, and the import of it.

## 3. Documentation and deferred-work reconciliation

- [x] `docs/execution-sandbox-isolation.md`: state the helper-trust rule beside the refusal-not-degradation law — an unconfined packaged helper refuses as tamper, an unconfined override or development helper refuses with the explicitly chosen unsandboxed realization as its stated remedy, and no unconfined helper ever runs a payload by default.
- [x] `docs/packaging-and-host-integration.md`: add the same rule to "How the engine finds the helper", including the deliberate development-workflow consequence.
- [x] `DEFERRED.md`: set the "Unconfined helper classification contradiction" entry to Completed with a `**Completion:**` line in the established style.

## 4. Validation

- [x] `bash scripts/dylint.sh`
- [x] `bash scripts/check.sh` (fmt, pedantic Clippy with warnings denied, architecture check, duplication ratchet, full workspace tests, coverage gate)
- [x] Fix every failure the gates report; make the local snapshot; `cargo clean`.
