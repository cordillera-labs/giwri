# Architecture-test contract assessment

**Status:** current architecture-evidence assessment; not a competing semantic specification  
**Date:** 2026-09-03  
**Purpose:** map GIWRI's load-bearing architecture claims to the kind of executable evidence required to support them, distinguish existing evidence from proxies and gaps, and carry the Reference Ritual architecture-test backlog forward as implementation evolves  
**Normative ownership:** specialist semantic documents continue to define behavior; this document indexes proof obligations and evidence quality

GIWRI already uses **architecture test** in a stronger sense than a static repository lint. The architecture-freeze synthesis says the Reference Ritual fixtures should become executable architecture tests. The fault-injection conformance document likewise treats a not-yet-implemented case as an architecture test when an implementation design that cannot represent the expected behavior would fail the specification.

The repository historically called `scripts/architecture-check.sh` an architecture check even though it enforces a narrow set of mechanically recognizable source/repository rules. That script is renamed to `scripts/rules-check.sh` by the same change that introduces this assessment.

> **Rules mechanically reject forbidden repository shapes. Architecture tests demonstrate that an implementation satisfies architectural behavior.**

---

## 1. Vocabulary

A **repository rule** rejects a mechanically recognizable source/repository shape without interpreting runtime behavior. Examples include forbidden generic module names and prohibited GIWRI persistence terminology. Repository rules are run through `scripts/rules-check.sh` today and are intended to live behind `giwri-dev rules check` later.

A **rule challenge test** proves that a repository rule still recognizes representative valid and forbidden fixtures and emits the expected diagnosis. This is anti-vacuity evidence for the rule. It does not prove a runtime architecture property.

An **architecture claim** is a load-bearing behavior or invariant owned by a normative semantic document. "Contract" in this document means the proof obligation created by that claim; it does not create a second source of semantic truth.

An **architecture conformance test** is executable evidence that an implementation satisfies an architecture claim at the layer where that claim is made. The mechanism depends on the claim.

A **conformance fixture** is one concrete executable scenario that realizes an architecture-test obligation. **Specimen** is preferred where the environment itself is part of the evidence, such as a real Linux kernel, a Nix host, or reset/power-loss-capable storage.

---

## 2. Core proof rule: exercise the layer of the claim

> **An architecture test must exercise the layer at which the architectural claim is made.**

A lower-level proxy may be useful evidence, but it does not discharge a stronger claim merely because both mention the same configuration.

| Architecture claim | Useful proxy | Evidence that actually discharges the claim |
| --- | --- | --- |
| a Waking is bounded by a resource ceiling | the ceiling parses/serializes; `SandboxSpec` contains it | a real payload/process tree is constrained by the actual enforcement mechanism, and retained provenance matches the envelope used |
| Preserve-before-Record survives power loss | process-death failpoint test | reset/power-loss-capable backend validation at the durable-write boundary |
| provider-neutral Runtime semantics | a source scan keeps provider names out of generic APIs | materially different provider shapes satisfy the same generic execution contract |
| mapped membership survives interruption | expansion syntax parses | membership is authoritative before child eligibility and restart reconstructs the same finite population |
| STDIO is immutable-value-only dataflow | output capture code writes bytes | interruption cannot turn partial stream state into workflow state, and downstream input crosses only through finalized immutable values |

Proxy evidence should be recorded as **partial**, not rounded up into conformance.

---

## 3. Evidence classes

The assessment uses evidence classes rather than forcing every claim into one test harness.

| Evidence class | What it proves | Typical mechanism |
| --- | --- | --- |
| **static repository rule** | forbidden source/repository shape is absent and mechanically rejected | `rules-check.sh`, typed lint, challenge fixtures |
| **pure/unit/encoding conformance** | closed vocabulary, deterministic transformation, canonical bytes, local invariant | unit tests, whole-set tests, pinned-byte fixtures |
| **behavioral execution fixture** | runtime behavior for a completed execution path | ordinary Rust integration/conformance tests |
| **restart/recovery/failpoint fixture** | durable facts reconstruct intended state after interruption | failpoints, abrupt process termination, reopen/recovery |
| **real-kernel/mechanism specimen** | an OS-level claim is enforced by the actual kernel mechanism | namespace/Landlock/rlimit/cgroup specimens |
| **cross-adapter/provider conformance** | a generic contract is not secretly one implementation's shape | shared suite over multiple adapters/providers |
| **replica/history divergence fixture** | mergeable/decentralized history semantics survive independent actors | copied histories, sibling continuations, merge/reconciliation scenarios |
| **external-system/durability validation** | a claim depends on reality outside one process/kernel abstraction | reset/power-loss-capable storage, clean-host packaging/security validation |
| **representability-only obligation** | not-yet-implemented architecture can express the required outcome without contradiction | executable model/spec fixture where possible; otherwise explicit tracked obligation |

An architecture claim may require more than one class.

---

## 4. Evidence status vocabulary

This assessment separates "a test exists" from "the architecture claim is established."

- **specified** — normative behavior is clear enough to state a proof obligation.
- **representable** — current design/data model can express the required case, but executable implementation may not exist.
- **executable-partial** — executable evidence exists, but it is proxy-only, lacks a required environment, or covers only part of the claim.
- **executable-conforming** — appropriate executable evidence exercises the claim at its stated layer for the supported environment.
- **environment-qualified** — conformance is established only on a named host/backend/environment; that qualification is part of the evidence.
- **open-gap** — required evidence is known to be missing.

These are assessment terms, not a persisted product enum.

---

## 5. Initial architecture-claim assessment

This is an initial cross-document inventory, not a declaration that every existing test has already been exhaustively traced. Where the repository has distributed evidence but no central audit, the gap is stated rather than guessed away.

| Architecture claim | Normative owner | Required evidence | Current assessment |
| --- | --- | --- | --- |
| semantic opacity of node purpose | `technical-spec.md`, control semantics | static/API boundary checks + behavioral generic workflows | **executable-partial** — generic APIs and boundary tests exist; a complete architecture-test inventory is not centralized |
| immutable-value graph dataflow | `state-transition-and-dataflow-semantics.md`, control semantics | behavioral routing + conflict + restart fixtures | **executable-partial** — implementation tests exist across activation/input-resolution work; Reference Ritual cross-feature audit remains |
| observation is not authority | state/dataflow semantics, control semantics | negative fixtures proving preserved/captured/telemetry evidence cannot manufacture authoritative success, output resolution, resource-limit cause, or effect outcome | **specified / executable-partial** — Preserve/Record and ambiguous-attempt tests cover pieces; the cross-cutting law is not yet centrally exercised |
| launch-phase taxonomy | control semantics | four-way lifecycle fixture: pre-Waking refusal; Waking + known `never_launched`; Waking with no result as potentially executed; Waking + terminal result | **executable-partial** — provider refusal, secret non-launch, and ambiguity tests exist separately; one canonical taxonomy fixture remains |
| Summon / Activation / Waking separation; retry != revenance | control semantics | multi-attempt provenance behavior + recurrence fixture | **specified / executable-partial** — core execution tests exist; the composite Reference Ritual case remains to be centrally audited |
| exact reuse is substitution, not retry | control semantics | behavioral reuse + provenance + retry-negative fixture | **executable-partial** — reuse machinery is implemented, but this assessment has not yet traced one canonical conformance fixture |
| Preserve-before-Record | `crash-and-power-loss-durability-contract.md` | failpoint + process-death/reopen + real power-loss-capable validation | **executable-partial** — structural/failpoint/process-death evidence exists; device-level power-loss validation remains explicitly open |
| Runtime provider neutrality | `runtime-environment-and-secret-semantics.md` | generic API boundary + cross-provider behavior | **environment-qualified / strong partial** — OCI and Nix exercise materially different realization shapes; source-scan evidence remains supporting evidence, not the whole proof |
| sandbox authority/isolation | `execution-sandbox-isolation.md` | real-kernel specimens + fail-closed unsupported-host behavior + adversarial path-race specimen for scope binding | **environment-qualified / open hardening gap** — kernel criteria exist on supported/available hosts; SHI-S2 now requires an exploit-first real-helper TOCTOU measurement followed by a deterministic forced-race regression and descriptor-anchored fix |
| mapped membership authoritative before children; Gather completeness | control semantics, gather encoding | interruption/restart + zero/partial population + mapped reuse | **specified / executable-partial** — implementation and encoding tests exist; the 17-fixture Reference Ritual audit remains open |
| ambiguous external effect recovery | effect ambiguity/retry semantics | launch/result crash matrix + safe/unsafe retry policy fixtures | **specified / executable-partial** — dedicated semantics/tests exist; composite Reference Ritual cases remain part of the current audit |
| divergent continuation and copied-vs-independent observation identity | execution identity / decentralized state | replica/history divergence scenarios | **specified / audit-open** — architecture owns the distinction; central executable-evidence inventory is not yet complete |
| causal partial order and compatible-history convergence | `causal-history-and-convergence-semantics.md` | property/model tests over merge permutations + replica divergence fixtures | **specified / executable-partial** — identity-preserving union, rival-claim behavior, and order-independence exist in domain tests; one canonical whole-model algebra fixture remains |
| STDIO crosses graph boundaries only through immutable values | state-transition/dataflow + control semantics | success/failure finalization + ambiguous interruption + stdin-from-immutable-value + finite capture/overflow end-to-end | **open-gap on this branch** — semantics are explicit; semantic overflow must fail as `stdio_capture_limit_exceeded`, diagnostic truncation must remain explicitly incomplete evidence, and live-stream/nonresume conformance must be implemented |
| every Waking is bounded work | `waking-resource-ceiling-semantics.md` | resolved `EffectiveResourceCeilings` inside the existing Waking envelope + real mechanism specimens + end-to-end recorded-ceilings match/refusal | **executable-partial** — finite wall clock is real; R0 must also close aggregate writable-storage and enabled-STDIO-capture bounds; execution-machine concurrent admission is outside this claim |
| Capture/Publish boundary operations do not mint Wakings and preserve authority/ambiguity semantics | `boundary-summon-semantics.md` | behavioral boundary execution + recovery + provenance + ambiguity fixture | **representable / planned** — implementation plans exist; execution conformance is not yet complete |

A later audit should add or split rows rather than forcing unrelated invariants into one line.

---

## 6. Reference Ritual architecture-test backlog

The architecture-freeze synthesis already names 17 fixtures. They remain historical obligations unless a newer normative document explicitly supersedes the expected behavior:

1. adaptive finite map from runtime collection;
2. stable-key map with reorder and duplicate content;
3. hybrid semantic + deterministic decomposition;
4. scoped visibility miss;
5. partial mapped contract failure;
6. map + interruption + resume;
7. expansion crash matrix around collection and membership record;
8. deterministic collection producer exact reuse;
9. stochastic collection producer fresh rerun;
10. mixed per-item child reuse;
11. map inside bounded recurrence;
12. ambiguous external effect with automatic retry forbidden;
13. explicit idempotency key permitting effect retry;
14. activation publication crash after CAS durability but before authoritative metadata record;
15. definition migration with partially completed expansion;
16. divergent continuation from the same unfinished graph frontier;
17. copied observation identity versus independent comparable execution.

This assessment does **not** rewrite those historical fixtures. It adds post-freeze obligations beside them:

18. **STDIO immutable-value boundary:** successful complete capture becomes a declared immutable value; semantic capture overflow terminalizes as `execution_failed/stdio_capture_limit_exceeded` rather than truncating into success; diagnostic-only overflow may retain explicitly truncated evidence; interruption leaves partial bytes non-authoritative; a later retry restarts from immutable inputs rather than stream/process state. **[Partly discharged 2026-09-05.]** The boundary is implemented in both directions — a `stdin` declaration materializing one immutable file value, and stream slots adapting `stdout`/`stderr` into declared values — with per-layer tests covering the authored surface, the enforced-ceiling transport, empty and overflowing captures, the derived diagnostic-retention policy, and the diagnostic-only `StdioFragment` an unobserved Waking records. What the Reference Ritual fixture still owes is the *composed* specimen: one Ritual carrying all of it through a real crash-and-restart, proving in one history that partial bytes were never authoritative and that the retry started from immutable inputs.
19. **Bounded Waking resource ceilings:** every launched Waking has finite recorded `EffectiveResourceCeilings` as part of its existing effective execution envelope; retry preserves them; a real mechanism enforces each claimed resource dimension or launch refuses; aggregate writable filesystem growth and enabled engine-owned STDIO capture are demonstrably finite. This fixture does not test or define execution-machine concurrent admission. **[STDIO clause discharged 2026-09-05.]** Engine-owned STDIO capture is now finite by mechanism rather than by promise: the engine creates the endpoint, holds the read end, and drains it with a reader bounded at `limit + 1` bytes, so the ceiling is enforced while the payload runs; a transport that cannot be established refuses before launch with `capture_unenforceable`; and each stream's effective ceiling is recorded on the Waking's envelope and preserved across retry. The aggregate writable-filesystem clause is untouched and remains open.
20. **Boundary Capture/Publish execution:** a boundary Activation performs the trusted operation without minting a Waking, records authority/provenance, and recovery preserves resolved/failed/ambiguous outcomes without replaying an ambiguous Publish.
21. **Launch-phase taxonomy:** separately exercise pre-Waking refusal, authorized known-never-launched, authorized/no-result ambiguity, and authorized terminal-result history; no fixture may infer process launch merely from missing or present incidental observations.
22. **Observation is not authority:** preserve/capture candidate bytes, telemetry, and other observations without the owning authority record and prove they cannot become semantic outputs, successful results, resource-limit causes, or effect conclusions.
23. **Sandbox scope-binding TOCTOU:** first measure the unmodified helper against a real-kernel pathname/symlink race and retain the exploit witness or environment-qualified negative result; then force the inspect→swap→bind interleaving deterministically and require descriptor-anchored hardening to fail closed. The synthetic challenge does not substitute for the real-helper measurement.
24. **Causal history and convergence algebra:** construct three independently advancing replicas containing copied observations, distinct concurrent observations, causal descendants, and rival lineage claims; merge every order/grouping and require the same authoritative fact closure, idempotent duplicate import, preserved concurrency, deterministic projections for the same closure, and no causal change from timestamp/UUID/order perturbation. A same-identity/different-body specimen must fail as integrity error rather than become a rival fact.

These are additions to the architecture-test backlog, not changes to the specialist documents that define their behavior.

---

## 7. Merge gating is separate from required architecture evidence

A required architecture proof is not automatically required on every PR.

Some evidence is cheap and deterministic enough to merge-gate continuously: pure semantics, canonical encodings, ordinary execution behavior, repository rules.

Other evidence may be host- or mechanism-qualified: kernel namespace behavior, Nix availability, AppArmor packaging, reset/power-loss storage validation. Those can be periodic, environment-qualified, or run on dedicated infrastructure.

> **If required evidence cannot run in the ordinary merge gate, the qualification remains explicit; it does not become green by omission.**

This document therefore tracks **proof obligation** separately from **CI cadence**.

---

## 8. No universal architecture-test harness is frozen

The assessment deliberately does not require one `architecture-tests/` directory, one runner, or one test framework.

Forcing canonical-byte tests, process-death fixtures, kernel isolation specimens, provider conformance, and external durability validation through one abstraction would erase useful differences in what those tests prove.

A later developer-facing command may aggregate or report architecture evidence, but execution machinery should remain appropriate to the claim.

```text
repository/source rules
    scripts/rules-check.sh
    scripts/rules-check.test.sh
        -> giwri-dev rules check/challenge/report

architecture contracts
    normative semantic docs
        -> behavior/restart/kernel/provider/history/external conformance
```

---

## 9. Anti-vacuity requirements for architecture tests

Architecture tests should preserve evidence that they can fail for the architecture defect they claim to detect.

At minimum:

- state the normative claim and source document;
- identify the layer exercised;
- establish relevant preconditions before asserting an absence;
- prefer a defect injection, negative fixture, alternate implementation shape, or mechanism challenge where practical;
- distinguish synthetic challenge evidence from field failures;
- do not allow one mock/stub to restate the same assumption the test claims to verify;
- record environment qualifications where the result depends on kernel/provider/backend behavior.

Rule Witness Analysis applies directly to repository rules. The same anti-vacuity principle applies more broadly to architecture tests even when the mechanism is not a repository rule.

---

## 10. Next work

The executable audit and gap-closing sequence is tracked in [`../agent-plans/2026-09-03-architecture-test-contract-plan.md`](../agent-plans/2026-09-03-architecture-test-contract-plan.md).

The first task is evidence inventory, not new harness construction: trace current tests to the claims above, promote only evidence that exercises the right layer, and leave every remaining gap explicit.