# Plan: finite `EffectiveResourceCeilings` for every Waking

**Date:** 2026-09-03
**Status:** Not Started
**Scope:** Generalize GIWRI's already-mandatory finite wall-clock ceiling into `EffectiveResourceCeilings`, the generic machine-resource-ceiling sub-component of the already-established effective Waking execution envelope; truth-test the existing `setrlimit` mechanisms before freezing public resource names; pin finite execution-policy defaults; add authored command-Summon ceilings; enforce them on every Waking path; retain exact effective-ceiling provenance and provable limit-hit evidence. Execution-machine concurrent-admission limits and Servitor scheduling are a distinct later design and are not specified here.
**Consumes:** [`docs/architecture-test-contract-assessment.md`](../docs/architecture-test-contract-assessment.md); [`docs/waking-resource-ceiling-semantics.md`](../docs/waking-resource-ceiling-semantics.md); [`docs/control-execution-semantics.md`](../docs/control-execution-semantics.md); [`docs/execution-sandbox-isolation.md`](../docs/execution-sandbox-isolation.md); [`docs/authored-surface-schema.md`](../docs/authored-surface-schema.md); `crates/giwri-exec/src/{activation.rs,waking.rs,exec_records.rs,terminal.rs}`; `crates/giwri-sandbox/src/{spec.rs,protocol.rs,supervision.rs,unsandboxed.rs,linux_namespaces.rs,bin/giwri-sandbox-helper.rs}`.
**Unblocks:** the V1 per-Waking resource-ceiling commitment; truthful per-Waking resource provenance; stronger cgroup-v2 enforcement/accounting without changing GIWRI's resource ontology; only after this plan is complete, a separate design pass for execution-machine admission and Servitor scheduling.
**Does not implement:** execution-machine concurrent-admission limits or their Servitor/scheduler model; worker pools, scheduler packing, reservations, resource requests, aggregate capacity, queue limits, or mapped-work throttling; LLM/API token, request, turn, tool-call, credit, or dollar budgets; service-specific quota/rate-limit accounting; a dedicated API/agent harness; aggregate graph budgets; GPU-specific accounting; cgroup-v2 deployment itself; arbitrary resource adaptation between retries.

## 1. Verified starting facts

- `crates/giwri-exec/src/activation.rs` defines a finite one-hour `DEFAULT_CEILING` when the Summon authors no `timeout` and states that an unbounded Waking is unacceptable. `ActivationPlan::effective_ceiling` resolves authored-or-default wall time.
- `docs/authored-surface-schema.md` already defines `timeout` as one attempt's wall-clock ceiling and keeps it on the command Summon rather than the Runtime.
- `SandboxSpec` already carries a `BTreeMap<ResourceCeiling, u64>` with mechanism-level slots for CPU seconds, address-space bytes, file-size bytes, open files, processes, and core-file bytes.
- the namespace helper applies every supplied `setrlimit` ceiling, but `docs/execution-sandbox-isolation.md` records that the executor currently supplies none; wall-clock timeout is the only populated product-path ceiling.
- the explicitly weak/unsandboxed implementation does not currently apply the `setrlimit` ceilings, so "every Waking" is not satisfied by wiring only the namespace sandbox.
- `DEFERRED.md` already tracks cgroup v2 as a future source of tighter CPU/memory/IO limits and accounting, with deployment/delegation unresolved.
- the existing effective Waking execution envelope is already an established architecture concept. This plan fills only its generic resource-ceiling sub-component; it does not introduce a second peer envelope.
- execution-machine concurrent-admission limits and Servitor scheduling are intentionally not designed here. That work starts only after the single-Waking ceiling model is fully defined, implemented, and conformance-tested.

These facts mean the work is an extension and truth-hardening of existing seams, not a new execution subsystem.

## 2. Settled design choices

1. **One resource-ceiling sub-component inside the existing Waking envelope.** The architecture-facing `EffectiveResourceCeilings` lives in execution semantics as a sub-component of the established effective Waking execution envelope. `giwri-sandbox::ResourceCeiling` is a backend translation target, not the public ontology.
2. **Finite effective values before authorization.** A Waking record/authorization never depends on an implicit local default. Every active `EffectiveResourceCeilings` dimension has one resolved finite value before Waking authorization.
3. **Summon contract + pinned execution-policy defaults.** Optional authoring may override finite defaults; omission never means unlimited.
4. **Runtime remains orthogonal.** Resource ceilings are one-attempt contracts like `timeout`, not properties of reusable Runtime definitions.
5. **No silent clamp or degradation.** A host/executor that cannot establish the resolved `EffectiveResourceCeilings` refuses before payload launch.
6. **Retry preserves `EffectiveResourceCeilings`.** Changing a ceiling is an explicit execution change, not an ordinary retry.
7. **Reuse/fault reasoning sees the resource-ceiling sub-component.** Effective resource values participate in the already-established Waking execution contract and fault locus.
8. **Configured limit != observed use != proven limit hit.** All three are separate retained facts.
9. **Generic system resources only.** API economics require a typed higher-level interface/harness and remain outside this plan.
10. **Machine admission is later and out of scope.** This plan bounds one Waking only. Hard simultaneous-execution limits belong to the execution machine/host and will be designed later together with Servitor scheduling policy, including remote execution. No concurrency/admission design begins until this plan is complete.
11. **Mechanism vocabulary is not frozen by enum accident.** The current six `setrlimit` variants are candidates; R0 decides which can truthfully support stable semantic claims before authored keys land.
12. **cgroup v2 is a strengthening backend.** It may later replace/augment individual enforcement mechanisms without changing `EffectiveResourceCeilings` or implying workflow-concurrency semantics.

## 3. R0 — mechanism-truth spike before schema freeze

**Goal:** determine exactly what each existing mechanism can honestly mean at Waking scope.

This slice follows the architecture-test contract: the proof must exercise the layer at which the claim is made. Encoding a ceiling or passing it into `SandboxSpec` is not evidence that the kernel actually bounded the launched Waking; the real mechanism specimen and end-to-end recorded-envelope check are separate obligations.

Write focused kernel/process fixtures before adding authored resource keys.

- [ ] Reassert the current wall-clock supervisor over the entire Waking process tree, including descendants that outlive the initial shell; pin timeout terminal classification and cleanup.
- [ ] CPU-time limit: single process, multi-threaded process, child process tree, catchable/terminal signal behavior.
- [ ] Address-space limit: allocation and mapping cases; record exactly what the mechanism bounds and refuse any "memory" label stronger than measured semantics.
- [ ] File-size limit: multiple writes and multiple files; establish that the claim is per-file if that is all the mechanism proves.
- [ ] Whole-Waking writable-storage footprint: demonstrate that per-file `RLIMIT_FSIZE` does not bound aggregate growth; spike truthful mechanisms for total writable bytes across declared writable scopes, scratch, and `/tmp`, plus file/entry proliferation. Do not mark bounded-work complete while a payload can exhaust machine storage by creating many individually legal files.
- [ ] Engine-owned stdout/stderr capture: establish finite per-stream byte ceilings when capture is enabled; prove semantic capture overflow cannot be surfaced as a complete semantic value and diagnostic-only overflow is explicitly marked truncated/incomplete.
- [ ] Open-files limit: descriptor exhaustion and inherited descriptors.
- [ ] Process-count limit: forks and threads under the actual nested-user-namespace identity; determine whether the mechanism is sufficiently Waking-local to expose as a public ceiling or must remain defense-in-depth.
- [ ] Core-file limit: crash specimen with zero ceiling; decide whether V1 fixes this at zero as engine policy rather than authoring it.
- [ ] Descendant inheritance for every retained candidate.
- [ ] Repeat semantic-envelope tests against the explicitly weak/unsandboxed execution path; if a path cannot enforce a retained candidate, prove fail-closed behavior instead.
- [ ] Add a measured table to `docs/execution-sandbox-isolation.md`: semantic candidate, actual kernel mechanism, measured scope, terminal behavior, portability caveat.
- [ ] Amend `docs/waking-resource-ceiling-semantics.md` §8 from candidate vocabulary to the closed first V1 vocabulary.
- [ ] No authored schema change lands before this table is reviewed.

**Stop condition:** if a current `setrlimit` variant cannot support an honest Waking-scoped public meaning, do not expose it merely because the backend enum already exists.

## 4. R1 — execution-layer `EffectiveResourceCeilings`

- [ ] Create `EffectiveResourceCeilings` in `giwri-exec` containing wall time plus the R0-approved closed dimensions, and integrate it into the existing durable/effective Waking-envelope representation rather than creating another peer envelope.
- [ ] Make active fields finite/nonzero where zero would mean "no work"; use explicit policy values where zero is meaningful.
- [ ] Move `ActivationPlan::effective_ceiling` into/behind `EffectiveResourceCeilings` while preserving current timeout behavior.
- [ ] Keep `giwri-sandbox::ResourceCeiling` as an enforcement adapter; add one exhaustive conversion from semantic dimensions to backend mechanisms.
- [ ] Add whole-set tests so a semantic dimension cannot be added without either an enforcement mapping or explicit unsupported/refusal path.
- [ ] Ensure `EffectiveResourceCeilings` participates in the existing effective Waking execution envelope and fault locus.

## 5. R2 — finite pinned execution resource policy

- [ ] Choose the narrowest existing non-secret execution-configuration surface that can pin per-graph-instance resource defaults; do not put defaults on Runtime definitions.
- [ ] Define one finite default for every R0-approved active dimension.
- [ ] Preserve the current one-hour wall-time default unless evidence motivates an explicit policy change.
- [ ] Record/pin the normalized effective resource policy at graph-instance admission.
- [ ] Resume on another executor must reconstruct the pinned defaults rather than consult that host's current local defaults.
- [ ] A host/operator hard maximum may refuse a single Waking whose resolved ceilings it cannot enforce; do not turn that fact into a scheduler-capacity or concurrency model, and never clamp the Waking's contract.
- [ ] Add `why` support capable of distinguishing authored value, policy default, and final effective value.

This slice may require a project/config schema change depending on the selected surface; decide that after inspecting the current effective-configuration representation rather than inventing a new file.

## 6. R3 — authored command-Summon resource ceilings

Only after R0/R2 have settled vocabulary and defaults:

- [ ] Add optional command-Summon resource declarations to `giwri-definition`.
- [ ] Keep `timeout` as the existing wall-time spelling unless there is a compelling migration reason; do not duplicate it inside a new resource table.
- [ ] Freeze canonical quantity grammars for byte/count/time fields. No executor-side parsing.
- [ ] Boundary Summons reject per-Waking resource-ceiling authoring because they create no Waking, just as they reject `timeout` today.
- [ ] Normalized Ritual identity preserves authored spelling; elaborated/effective execution state carries resolved semantic values.
- [ ] Bump the Ritual-domain schema additively and extend worked examples/located validation tests.
- [ ] Do not add API/model/provider-specific fields.

## 7. R4 — Waking authorization and durable provenance

- [ ] Resolve the complete `EffectiveResourceCeilings` sub-component before Waking authorization.
- [ ] Add `EffectiveResourceCeilings` to the durable Waking body or the minimal existing execution-envelope representation that already owns these facts; do not introduce a second Waking-envelope authority.
- [ ] Preserve enough source information to explain authored versus defaulted values without making default origin alter numeric enforcement semantics.
- [ ] Update decoders, canonical encodings, whole-set tests, recovery readers, `why waking`, and machine JSON.
- [ ] A historical Waking must remain explainable without consulting the current binary's default constants.

## 8. R5 — enforce the baseline on every Waking path

### Sandboxed namespace path

- [ ] Populate `SandboxSpec.ceilings` from `EffectiveResourceCeilings`.
- [ ] Assert the helper receives every mapped ceiling.
- [ ] Keep wall-clock supervisor and process-tree kill as the outer lifetime bound.
- [ ] Add integration specimens for each retained R0 dimension through the packaged helper path where host support permits.

### Explicit weak/unsandboxed path

Today this path documents that resource ceilings are not applied.

- [ ] Either route launch through a safe bounded helper that can establish the same approved ceilings before payload `exec`, or make the backend reject any envelope it cannot enforce.
- [ ] Do not describe weak realization or weaker filesystem isolation as permission for best-effort resource enforcement.
- [ ] Conformance must prove the recorded `EffectiveResourceCeilings` are exactly what was enforced, or that no Waking launched.

## 9. R6 — terminal classification and observed usage

- [ ] Add a closed typed resource-limit detail only for mechanisms whose cause can be established by the executor/backend.
- [ ] When semantic STDIO capture lands, add the reserved `execution_failed/stdio_capture_limit_exceeded` terminal detail and per-stream capture facts. Diagnostic truncation alone remains evidence metadata and does not replace the payload's real disposition.
- [ ] Do not infer complete-stream length from a truncated diagnostic fragment unless the capture mechanism actually continued counting discarded bytes.
- [ ] Preserve ordinary signal/exit/infrastructure classification when the backend cannot prove a configured resource ceiling caused it.
- [ ] Never classify from stdout/stderr prose.
- [ ] Retain optional observed-use fields separately from configured ceilings.
- [ ] Keep telemetry samples/nonterminal counters out of authoritative workflow state.
- [ ] Ensure failure-evidence retention remains independent from resource observations.

A cgroup-v2 follow-on can later add stronger group-level observations without rewriting these distinctions.

## 10. R7 — retry, reuse, recovery, and explanation conformance

- [ ] Retry of one Activation has byte-identical `EffectiveResourceCeilings`.
- [ ] Recovery reconstructs those ceilings from pinned/recorded state and never re-defaults from a newer binary or host.
- [ ] Changing `EffectiveResourceCeilings` is represented as changed execution context, never an unnoticed retry mutation.
- [ ] Exact substitution compatibility includes `EffectiveResourceCeilings` according to the frozen reuse/fault-locus rules.
- [ ] `why waking` renders authored/default/effective ceilings and enforcement backend.
- [ ] Historical analysis can compare effective resource-ceiling values without log scraping.
- [ ] A Waking refused for unsupported resource enforcement is visibly different from a payload execution failure.

## 11. R8 — execution-machine admission and Servitor scheduling are deliberately later

There is no concurrency/admission design slice inside this plan.

Only **after R0-R7 and the acceptance gate have completed** should GIWRI open a separate architecture/design pass that jointly treats Servitor scheduling and execution-machine admission. The hard simultaneous-execution ceiling belongs to the machine/host where payloads run, not to a workflow or Servitor identity. A scheduler may use machine-advertised capacity and choose where to propose eligible work; the execution machine remains responsible for enforcing its own admission limit, including under remote management or multiple coordinators.

Until then, this plan must not define or reserve semantics for worker pools, resource requests, reservations, aggregate capacity, queue limits, bin-packing, mapped-work throttling, remote leases, or other concurrent-execution controls. `EffectiveResourceCeilings` answers only how one Waking is bounded, and a Waking is not a capacity reservation.

## 12. cgroup-v2 follow-on

Keep the existing cgroup-v2 deferred item separate.

Once R0-R7 establish `EffectiveResourceCeilings` and baseline enforcement:

- [ ] spike systemd delegation versus direct cgroupfs under supported deployment environments;
- [ ] evaluate whole-Waking memory, PIDs/tasks, CPU bandwidth/accounting, and I/O controllers;
- [ ] map stronger mechanisms onto existing semantic dimensions where meanings match;
- [ ] introduce a new semantic dimension only when mechanism and use case justify one;
- [ ] preserve fail-closed behavior when requested stronger per-Waking ceilings cannot be established.

## 13. Acceptance gate

This plan is complete when:

1. every launched Waking has fully resolved finite `EffectiveResourceCeilings` over the active V1 resource vocabulary;
2. those exact ceilings are retained and explainable as part of the existing effective Waking execution envelope;
3. every active semantic dimension has a measured enforcement path or launch refusal;
4. sandboxed and explicitly weak/unsandboxed execution are both truthful;
5. retry preserves `EffectiveResourceCeilings` exactly;
6. recovery never re-defaults historical work;
7. reuse/fault reasoning includes `EffectiveResourceCeilings` as part of the established Waking execution contract;
8. typed limit-hit outcomes are never inferred from application logs;
9. the authored surface contains only generic system-resource ceilings;
10. execution-machine admission limits and Servitor scheduling remain undesigned by this plan and are deferred to a joint architecture pass after this acceptance gate;
11. API/agent economic budgets have not entered the generic command ontology;
12. enabled semantic STDIO capture is finitely bounded and fails typed on overflow rather than truncating into success;
13. whole-Waking writable-storage growth has a truthful finite bound or explicit refusal path beyond per-file `RLIMIT_FSIZE`;
14. workspace quality gates and real-kernel conformance fixtures pass on the supported host configuration.
