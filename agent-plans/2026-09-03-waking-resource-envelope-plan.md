# Plan: finite effective resource envelopes for every Waking

**Date:** 2026-09-03
**Status:** Not Started
**Scope:** Generalize GIWRI's already-mandatory finite wall-clock ceiling into a fully resolved per-Waking generic machine-resource envelope; truth-test the existing `setrlimit` mechanisms before freezing public resource names; pin finite execution-policy defaults; add authored command-Summon ceilings; enforce them on every Waking path; retain exact effective envelope provenance and provable limit-hit evidence; keep scheduler concurrency and application/API economics separate.
**Consumes:** [`docs/architecture-test-contract-assessment.md`](../docs/architecture-test-contract-assessment.md); [`docs/waking-resource-envelope-semantics.md`](../docs/waking-resource-envelope-semantics.md); [`docs/control-execution-semantics.md`](../docs/control-execution-semantics.md); [`docs/execution-sandbox-isolation.md`](../docs/execution-sandbox-isolation.md); [`docs/authored-surface-schema.md`](../docs/authored-surface-schema.md); `crates/giwri-exec/src/{activation.rs,waking.rs,exec_records.rs,terminal.rs}`; `crates/giwri-sandbox/src/{spec.rs,protocol.rs,supervision.rs,unsandboxed.rs,linux_namespaces.rs,bin/giwri-sandbox-helper.rs}`.
**Unblocks:** the V1 "basic resource ceilings" commitment; truthful per-Waking resource provenance; later scheduler resource admission using a stable generic vocabulary; stronger cgroup-v2 enforcement/accounting without changing GIWRI's resource ontology.
**Does not implement:** LLM/API token, request, turn, tool-call, credit, or dollar budgets; service-specific quota/rate-limit accounting; a dedicated API/agent harness; scheduler packing/reservations; aggregate graph budgets; GPU-specific accounting; cgroup-v2 deployment itself; arbitrary resource adaptation between retries.

## 1. Verified starting facts

- `crates/giwri-exec/src/activation.rs` defines a finite one-hour `DEFAULT_CEILING` when the Summon authors no `timeout` and states that an unbounded Waking is unacceptable. `ActivationPlan::effective_ceiling` resolves authored-or-default wall time.
- `docs/authored-surface-schema.md` already defines `timeout` as one attempt's wall-clock ceiling and keeps it on the command Summon rather than the Runtime.
- `SandboxSpec` already carries a `BTreeMap<ResourceCeiling, u64>` with mechanism-level slots for CPU seconds, address-space bytes, file-size bytes, open files, processes, and core-file bytes.
- the namespace helper applies every supplied `setrlimit` ceiling, but `docs/execution-sandbox-isolation.md` records that the executor currently supplies none; wall-clock timeout is the only populated product-path ceiling.
- the explicitly weak/unsandboxed implementation does not currently apply the `setrlimit` ceilings, so "every Waking" is not satisfied by wiring only the namespace sandbox.
- `DEFERRED.md` already tracks cgroup v2 as a future source of tighter CPU/memory/IO limits and accounting, with deployment/delegation unresolved.
- the roadmap currently conflates per-Waking resource ceilings with concurrency ceilings; this plan separates them.

These facts mean the work is an extension and truth-hardening of existing seams, not a new execution subsystem.

## 2. Settled design choices

1. **One semantic type above the sandbox.** The architecture-facing `EffectiveResourceEnvelope` lives in execution semantics. `giwri-sandbox::ResourceCeiling` is a backend translation target, not the public ontology.
2. **Finite effective values before authorization.** A Waking record/authorization never depends on an implicit local default. Every active resource-envelope dimension has one resolved finite value.
3. **Summon contract + pinned execution-policy defaults.** Optional authoring may override finite defaults; omission never means unlimited.
4. **Runtime remains orthogonal.** Resource ceilings are one-attempt contracts like `timeout`, not properties of reusable Runtime definitions.
5. **No silent clamp or degradation.** A host/executor that cannot establish the resolved envelope refuses before payload launch.
6. **Retry preserves the envelope.** Changing a ceiling is an explicit execution change, not an ordinary retry.
7. **Reuse/fault reasoning sees the envelope.** Effective resource values participate in execution compatibility and fault locus.
8. **Configured limit != observed use != proven limit hit.** All three are separate retained facts.
9. **Generic system resources only.** API economics require a typed higher-level interface/harness and remain outside this plan.
10. **Concurrency remains separate.** This plan bounds one Waking. Scheduler capacity/admission is another plan.
11. **Mechanism vocabulary is not frozen by enum accident.** The current six `setrlimit` variants are candidates; R0 decides which can truthfully support stable semantic claims before authored keys land.
12. **cgroup v2 is a strengthening backend.** It may later replace/augment individual enforcement mechanisms without changing the top-level envelope model.

## 3. R0 — mechanism-truth spike before schema freeze

**Goal:** determine exactly what each existing mechanism can honestly mean at Waking scope.

This slice follows the architecture-test contract: the proof must exercise the layer at which the claim is made. Encoding a ceiling or passing it into `SandboxSpec` is not evidence that the kernel actually bounded the launched Waking; the real mechanism specimen and end-to-end recorded-envelope check are separate obligations.

Write focused kernel/process fixtures before adding authored resource keys.

- [ ] Reassert the current wall-clock supervisor over the entire Waking process tree, including descendants that outlive the initial shell; pin timeout terminal classification and cleanup.
- [ ] CPU-time limit: single process, multi-threaded process, child process tree, catchable/terminal signal behavior.
- [ ] Address-space limit: allocation and mapping cases; record exactly what the mechanism bounds and refuse any "memory" label stronger than measured semantics.
- [ ] File-size limit: multiple writes and multiple files; establish that the claim is per-file if that is all the mechanism proves.
- [ ] Open-files limit: descriptor exhaustion and inherited descriptors.
- [ ] Process-count limit: forks and threads under the actual nested-user-namespace identity; determine whether the mechanism is sufficiently Waking-local to expose as a public ceiling or must remain defense-in-depth.
- [ ] Core-file limit: crash specimen with zero ceiling; decide whether V1 fixes this at zero as engine policy rather than authoring it.
- [ ] Descendant inheritance for every retained candidate.
- [ ] Repeat semantic-envelope tests against the explicitly weak/unsandboxed execution path; if a path cannot enforce a retained candidate, prove fail-closed behavior instead.
- [ ] Add a measured table to `docs/execution-sandbox-isolation.md`: semantic candidate, actual kernel mechanism, measured scope, terminal behavior, portability caveat.
- [ ] Amend `docs/waking-resource-envelope-semantics.md` §8 from candidate vocabulary to the closed first V1 vocabulary.
- [ ] No authored schema change lands before this table is reviewed.

**Stop condition:** if a current `setrlimit` variant cannot support an honest Waking-scoped public meaning, do not expose it merely because the backend enum already exists.

## 4. R1 — execution-layer resource-envelope type

- [ ] Create `EffectiveResourceEnvelope` in `giwri-exec` containing wall time plus the R0-approved closed dimensions.
- [ ] Make active fields finite/nonzero where zero would mean "no work"; use explicit policy values where zero is meaningful.
- [ ] Move `ActivationPlan::effective_ceiling` into/behind this envelope while preserving current timeout behavior.
- [ ] Keep `giwri-sandbox::ResourceCeiling` as an enforcement adapter; add one exhaustive conversion from semantic dimensions to backend mechanisms.
- [ ] Add whole-set tests so a semantic dimension cannot be added without either an enforcement mapping or explicit unsupported/refusal path.
- [ ] Ensure effective envelope participates in the existing effective execution/fault locus.

## 5. R2 — finite pinned execution resource policy

- [ ] Choose the narrowest existing non-secret execution-configuration surface that can pin per-graph-instance resource defaults; do not put defaults on Runtime definitions.
- [ ] Define one finite default for every R0-approved active dimension.
- [ ] Preserve the current one-hour wall-time default unless evidence motivates an explicit policy change.
- [ ] Record/pin the normalized effective resource policy at graph-instance admission.
- [ ] Resume on another executor must reconstruct the pinned defaults rather than consult that host's current local defaults.
- [ ] Host/operator maximums are admission constraints: if lower than the resolved requested envelope, refuse rather than clamp.
- [ ] Add `why` support capable of distinguishing authored value, policy default, and final effective value.

This slice may require a project/config schema change depending on the selected surface; decide that after inspecting the current effective-configuration representation rather than inventing a new file.

## 6. R3 — authored command-Summon resource ceilings

Only after R0/R2 have settled vocabulary and defaults:

- [ ] Add optional command-Summon resource declarations to `giwri-definition`.
- [ ] Keep `timeout` as the existing wall-time spelling unless there is a compelling migration reason; do not duplicate it inside a new resource table.
- [ ] Freeze canonical quantity grammars for byte/count/time fields. No executor-side parsing.
- [ ] Boundary Summons reject resource-envelope authoring because they create no Waking, just as they reject `timeout` today.
- [ ] Normalized Ritual identity preserves authored spelling; elaborated/effective execution state carries resolved semantic values.
- [ ] Bump the Ritual-domain schema additively and extend worked examples/located validation tests.
- [ ] Do not add API/model/provider-specific fields.

## 7. R4 — Waking authorization and durable provenance

- [ ] Resolve the complete effective envelope before Waking authorization.
- [ ] Add the effective envelope to the durable Waking body or the minimal independently versioned record relation that already owns execution-envelope facts.
- [ ] Preserve enough source information to explain authored versus defaulted values without making default origin alter numeric enforcement semantics.
- [ ] Update decoders, canonical encodings, whole-set tests, recovery readers, `why waking`, and machine JSON.
- [ ] A historical Waking must remain explainable without consulting the current binary's default constants.

## 8. R5 — enforce the baseline on every Waking path

### Sandboxed namespace path

- [ ] Populate `SandboxSpec.ceilings` from the effective semantic envelope.
- [ ] Assert the helper receives every mapped ceiling.
- [ ] Keep wall-clock supervisor and process-tree kill as the outer lifetime bound.
- [ ] Add integration specimens for each retained R0 dimension through the packaged helper path where host support permits.

### Explicit weak/unsandboxed path

Today this path documents that resource ceilings are not applied.

- [ ] Either route launch through a safe bounded helper that can establish the same approved ceilings before payload `exec`, or make the backend reject any envelope it cannot enforce.
- [ ] Do not describe weak realization or weaker filesystem isolation as permission for best-effort resource enforcement.
- [ ] Conformance must prove the recorded envelope is exactly what was enforced, or that no Waking launched.

## 9. R6 — terminal classification and observed usage

- [ ] Add a closed typed resource-limit detail only for mechanisms whose cause can be established by the executor/backend.
- [ ] Preserve ordinary signal/exit/infrastructure classification when the backend cannot prove a configured resource ceiling caused it.
- [ ] Never classify from stdout/stderr prose.
- [ ] Retain optional observed-use fields separately from configured ceilings.
- [ ] Keep telemetry samples/nonterminal counters out of authoritative workflow state.
- [ ] Ensure failure-evidence retention remains independent from resource observations.

A cgroup-v2 follow-on can later add stronger group-level observations without rewriting these distinctions.

## 10. R7 — retry, reuse, recovery, and explanation conformance

- [ ] Retry of one Activation has byte-identical effective resource envelope.
- [ ] Recovery reconstructs that envelope from pinned/recorded state and never re-defaults from a newer binary or host.
- [ ] Changing a resource envelope is represented as changed execution context, never an unnoticed retry mutation.
- [ ] Exact substitution compatibility includes the effective resource envelope according to the frozen reuse/fault-locus rules.
- [ ] `why waking` renders authored/default/effective ceilings and enforcement backend.
- [ ] Historical analysis can compare effective envelope values without log scraping.
- [ ] A Waking refused for unsupported resource enforcement is visibly different from a payload execution failure.

## 11. R8 — separate scheduler/concurrency follow-on

This plan does **not** solve aggregate admission.

After the per-Waking vocabulary is stable, open a separate plan for executor capacity, concurrency limits, optional resource requirements/reservations, and mapped-cardinality admission. Reuse resource names only where their scheduling meaning is explicitly defined, and never treat per-Waking ceilings as proof that arbitrary concurrency is safe.

## 12. cgroup-v2 follow-on

Keep the existing cgroup-v2 deferred item separate.

Once R0-R7 establish the resource ontology and baseline enforcement:

- [ ] spike systemd delegation versus direct cgroupfs under supported deployment environments;
- [ ] evaluate whole-Waking memory, PIDs/tasks, CPU bandwidth/accounting, and I/O controllers;
- [ ] map stronger mechanisms onto existing semantic dimensions where meanings match;
- [ ] introduce a new semantic dimension only when mechanism and use case justify one;
- [ ] preserve fail-closed behavior when a requested stronger envelope cannot be established.

## 13. Acceptance gate

This plan is complete when:

1. every launched Waking has a fully resolved finite effective envelope over the active V1 resource vocabulary;
2. the exact envelope is retained and explainable;
3. every active semantic dimension has a measured enforcement path or launch refusal;
4. sandboxed and explicitly weak/unsandboxed execution are both truthful;
5. retry preserves the envelope exactly;
6. recovery never re-defaults historical work;
7. reuse/fault reasoning includes the envelope;
8. typed limit-hit outcomes are never inferred from application logs;
9. the authored surface contains only generic system-resource ceilings;
10. scheduler concurrency remains a separately tracked problem;
11. API/agent economic budgets have not entered the generic command ontology;
12. workspace quality gates and real-kernel conformance fixtures pass on the supported host configuration.
