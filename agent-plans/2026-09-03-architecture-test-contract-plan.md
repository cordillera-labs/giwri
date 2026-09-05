# Plan: architecture-test contract audit and conformance closure

**Date:** 2026-09-03
**Status:** In Progress
**Scope:** turn the architecture-test contract assessment into a maintained evidence inventory, trace existing tests to normative claims, identify proxy-only and missing evidence, and close the highest-value architecture-conformance gaps without forcing unrelated proof mechanisms into one harness.
**Consumes:** [`docs/architecture-test-contract-assessment.md`](../docs/architecture-test-contract-assessment.md); [`docs/architecture-freeze-synthesis.md`](../docs/architecture-freeze-synthesis.md); the specialist normative semantic documents named by the assessment; existing conformance tests and mechanism reports.
**Already landed with the assessment:** the old architecture-check script names are retired in favor of `scripts/rules-check.sh` and `scripts/rules-check.test.sh`, with CI/current documentation updated to reserve "architecture test" for behavioral conformance.
**Does not implement:** a universal architecture-test runner; a new product ontology; duplicate semantic specifications; automatic promotion of every proof into an every-PR gate; fake power-loss evidence from ordinary process termination; a scoring system that reduces heterogeneous architecture evidence to one number.

## 1. A0 — evidence inventory before new tests

For every row in `docs/architecture-test-contract-assessment.md`:

- [x] name the exact normative section(s) that own the expected behavior;
- [x] enumerate current executable tests/specimens/reports that claim relevant coverage;
- [x] classify each by evidence class;
- [x] record whether it exercises the architecture layer directly or is only proxy/supporting evidence;
- [x] record environment/backend qualifications;
- [x] identify anti-vacuity evidence: negative fixture, defect injection, alternate adapter/provider, failpoint, or other challenge;
- [x] leave an explicit gap when no appropriate executable proof exists.

Do not write new implementation code during A0 merely to make the table greener.

**Deliverable:** update the assessment's initial matrix into a traced inventory with concrete file/test references and no unsupported "covered" labels.

## 2. A1 — Reference Ritual fixture reconciliation

- [x] map each of the freeze synthesis's 17 fixtures to the current normative semantics that own its expected outcome;
- [x] identify which fixtures already exist as equivalent executable tests under different names;
- [x] mark genuinely missing composite fixtures;
- [x] preserve the original 17-item numbering for provenance rather than silently rewriting the freeze artifact;
- [x] add the post-freeze STDIO, bounded-Waking, and boundary Capture/Publish obligations as separate current items;
- [x] identify any historical fixture whose premise has been superseded and point to the exact newer normative decision rather than deleting it.

## 3. A2 — lightweight architecture-test index

After A0/A1 reveal the real shape:

- [x] choose the smallest maintainable index format for claim -> normative owner -> evidence -> environment -> status;
- [x] keep it documentation-first unless automation clearly reduces drift;
- [x] do not create a persisted product schema or one universal test framework;
- [x] if machine-readable metadata earns its place, keep it repository tooling only and report from existing test mechanisms rather than reimplementing them.

## 4. A3 — close semantic/restart gaps first

Prioritize architecture claims that are cheap to test continuously and costly to get wrong:

- [ ] immutable-value input routing and input-conflict behavior;
- [ ] Summon / Activation / Waking identity, retry versus revenance;
- [ ] the four-state launch taxonomy: pre-Waking refusal, known never launched, potentially executed/no result, known terminal result;
- [ ] observation-is-not-authority negatives across preserved bytes, candidate evidence, and telemetry;
- [ ] exact substitution versus retry;
- [ ] mapped membership authoritative-before-child eligibility;
- [ ] Gather zero/partial/interrupted populations;
- [ ] ambiguous effect retry/refusal;
- [ ] divergent continuation and copied-vs-independent observation identity.

Prefer composite fixtures only where they prove an interaction not already established by smaller conformance tests.

## 5. A4 — STDIO immutable-value conformance

- [ ] known success: declared stdout/stderr capture finalizes to immutable value(s) before downstream binding;
- [ ] known failure: configured captures may survive as immutable failure evidence without resolving downstream semantic slots;
- [ ] ambiguous interruption: partial capture cannot establish success, effect outcome, output slot, or resume cursor;
- [ ] retry: new Waking restarts from the Activation's immutable inputs rather than continuing an old pipe/process;
- [ ] stdin: immutable value materializes into process stdin;
- [ ] semantic capture overflow: no truncation into a semantic value; terminal detail is `execution_failed/stdio_capture_limit_exceeded`;
- [ ] diagnostic capture overflow: retained fragment is explicitly truncated/incomplete and does not replace the Waking's actual disposition;
- [ ] negative architecture fixture: no live inter-Waking pipe/channel edge exists.

## 6. A5 — bounded-Waking resource conformance

This plan reviews the resource implementation plan's tests rather than duplicating that implementation work.

- [ ] R0 mechanism-truth specimens exercise actual kernel/process behavior rather than enum/configuration plumbing;
- [ ] semantic tests prove every authorized Waking has fully resolved finite `EffectiveResourceCeilings` as part of the existing effective Waking execution envelope;
- [ ] retry tests prove identical `EffectiveResourceCeilings` across Wakings of one Activation;
- [ ] end-to-end tests prove recorded `EffectiveResourceCeilings` equal the enforced ceilings;
- [ ] unsupported enforcement proves pre-launch refusal rather than silent degradation;
- [ ] resource-limit cause is typed only where backend evidence establishes it;
- [ ] aggregate writable-storage specimens prove that many individually legal files cannot bypass the Waking's finite bound;
- [ ] enabled stdout/stderr capture is finitely bounded through engine-owned storage as part of `EffectiveResourceCeilings`;
- [ ] do not add machine-concurrency assertions here: execution-machine admission and Servitor scheduling have a separate later architecture/design pass after the single-Waking ceiling work is complete.

## 7. A6 — environment-qualified evidence

Inventory and preserve the qualification for tests that cannot honestly be universal:

- [ ] Linux namespace/Landlock/kernel-isolation specimens;
- [ ] Nix/OCI provider-specific realization tests;
- [ ] AppArmor clean-host validation;
- [ ] device/reset/power-loss durability validation;
- [ ] future cgroup-v2 enforcement/accounting.

For each, distinguish unsupported host -> explicit skip/refusal/qualification; not yet measured -> open gap; measured on named environment -> environment-qualified evidence.

Never translate "could not run here" into "passed."

## 8. A7 — repository tooling/reporting integration

Only after the inventory is stable:

- [ ] keep `giwri-dev rules check/challenge/report` scoped to repository rules;
- [ ] decide whether `giwri-dev check` should report the merge-gated architecture-conformance subset explicitly;
- [ ] if an architecture-evidence report command is useful, choose a distinct surface rather than hiding it under `rules`;
- [ ] ensure CI step names say "Repository rules" for `rules-check` and reserve "architecture conformance" for behavioral proof;
- [ ] update contributor documentation with any final command surface.

No new command is required merely to complete the architecture-test audit.

## 9. A8 — gating policy after evidence exists

For each architecture conformance obligation:

- [ ] decide whether it is every-PR, scheduled/periodic, dedicated-host, release-gated, or manual evidence;
- [ ] base cadence on cost/environment and failure risk, not naming;
- [ ] ensure required but non-PR evidence stays visible in the assessment;
- [ ] never let absence from the ordinary CI matrix imply satisfaction.

## 10. Validation

- [ ] `bash scripts/rules-check.test.sh` passes.
- [ ] `bash scripts/rules-check.sh` passes.
- [ ] `bash scripts/check.sh` invokes the renamed scripts and remains green.
- [ ] CI workflow references only the renamed repository-rule scripts.
- [ ] current non-historical docs use "repository rule" for static source constraints and "architecture test/conformance" for behavioral proof.
- [ ] historical completed plans may retain old command names as provenance; no live automation depends on them.
- [ ] the architecture-test assessment contains no claim of conformance unsupported by the traced evidence inventory.
