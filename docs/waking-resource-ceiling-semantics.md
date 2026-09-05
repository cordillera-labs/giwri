# Waking resource-ceiling semantics

**Status:** normative architecture decision; the bounded-work law is frozen, while the exact first post-timeout resource vocabulary and authored syntax remain gated on the mechanism-truth spike in §8 and the implementation plan  
**Scope:** the `EffectiveResourceCeilings` sub-component of the already-established effective Waking execution envelope: per-Waking generic machine-resource ceilings, their resolution, retry/reuse consequences, executor enforcement/refusal, and resource observations  
**Non-goals:** execution-machine concurrent-admission limits and their Servitor/scheduler design; scheduler packing, reservations, resource requests, aggregate capacity, or mapped-work throttling; API/provider dollar budgets, LLM token/turn/tool-call budgets, SaaS quotas or rate limits, service-specific request accounting, semantic interpretation of arbitrary commands, GPU-specific accounting, or a general economic-budget system

GIWRI executes semantically opaque arbitrary commands. That does not mean one physical attempt is allowed to consume unbounded machine resources.

> **Every Waking is bounded work.**

For GIWRI, **bounded work** means that before one physical Waking is authorized, the resource-ceiling component of its effective execution contract has been resolved to explicit finite values for every supported dimension. Those values are retained as part of the Waking's effective execution envelope and provenance. They bound generic machine resources GIWRI can state and enforce without knowing whether the command is an agent, compiler, renderer, test, simulator, HTTP client, or ordinary script.

This is deliberately narrower than saying GIWRI can bound every externally observable cost a command might incur.

> **GIWRI bounds the execution it controls. It does not infer the economics of arbitrary external services used by that execution.**

The existing wall-clock rule is the first implemented instance of this architecture. A command Summon may omit `timeout`, but an effective Waking is still given a finite default wall-clock ceiling before launch. The architecture generalizes that rule to a closed set of generic resource dimensions rather than inventing a separate budget model.

---

## 1. `EffectiveResourceCeilings` within the effective Waking execution envelope

GIWRI already has one broader semantic concept: the **effective Waking execution envelope**, containing the behavior-affecting execution facts that determine what a Waking can observe, execute, access, produce, or is permitted to do. Resource limits do not introduce a second peer envelope.

The semantic resource sub-component is **`EffectiveResourceCeilings`** for one physical Waking.

Conceptually:

```text
pinned command Summon
    optional authored resource ceilings
                 +
pinned execution resource policy
    finite defaults for omitted dimensions
                 |
                 v
EffectiveResourceCeilings
    fully resolved
    finite on every active dimension
                 |
                 v
resource-ceiling component of
existing effective Waking execution envelope
                 |
                 v
Waking authorization
                 |
                 v
executor enforcement
```

`EffectiveResourceCeilings` is the architecture-facing name for this sub-component. Its exact durable field layout remains implementation work; it must integrate into the existing Waking execution-envelope/provenance model rather than create a second Waking-envelope authority.

Required laws:

1. no Waking is authorized until its `EffectiveResourceCeilings` are resolved;
2. every dimension present in the active resource-ceiling schema has one explicit finite effective ceiling;
3. omitted authoring means "use the pinned execution-policy default," never "unlimited";
4. the `EffectiveResourceCeilings` are retained or reconstructable as Waking provenance before later analysis or retry/reuse reasoning depends on them;
5. an executor that cannot enforce a required effective ceiling refuses the Waking before payload launch rather than silently weakening the ceilings;
6. an executor or host policy that permits less than the resolved ceilings refuses rather than silently clamping the attempt into a different execution contract;
7. implementation-specific enforcement knobs are not themselves the semantic vocabulary.

The current one-hour default wall-clock ceiling is an implementation of these laws for one dimension, not a complete resource ontology.

---

## 2. What belongs in `EffectiveResourceCeilings`

A resource dimension belongs in GIWRI's generic Waking resource-ceiling set only when all of the following are true:

- it has meaning for an arbitrary operating-system process without interpreting the command's purpose;
- GIWRI can express it as an execution ceiling rather than an application-specific success criterion;
- an execution backend can enforce or truthfully refuse it;
- the effective value can be recorded in a stable engine-owned vocabulary;
- changing it can materially change execution behavior and therefore belongs in provenance/reuse/fault reasoning.

This intentionally excludes concepts whose meaning exists only inside a higher-level harness or external service.

For example, an arbitrary command may invoke an LLM API, cloud database, paid build service, or proprietary simulator. GIWRI cannot generically know whether one request costs money, how many provider tokens it consumes, whether a response represents one "turn," or which subprocess actually owns that accounting.

Therefore the generic Waking resource-ceiling set does **not** include model tokens, agent turns, tool calls, API request counts, provider credits/dollar cost, SaaS quota state, or domain-specific work units. A future typed API or agent-harness integration could own such semantics because that integration would understand the operation it mediates. That would be a separate interface layered on GIWRI, not a reason for the generic command kernel to pretend arbitrary shell commands expose those concepts.

---

## 3. Resource ceilings belong to the attempt contract, not the Runtime

A Runtime describes reusable executable userspace and ambient authority. Resource ceilings describe how much generic machine resource one physical attempt may consume.

The existing `timeout` placement establishes the rule:

> **Per-Waking resource ceilings are attempt contracts. They are not Runtime-definition properties.**

A command Summon may eventually author resource ceilings beside `timeout`. Omitted ceilings are filled from pinned execution resource policy. The Runtime the Summon selects does not narrow or extend them.

This keeps two independent questions separate: can this Runtime provide the userspace/authority required to run the command, and can this executor enforce the effective resource ceilings required for this Waking? An executor must answer both before payload launch.

---

## 4. Authored ceilings, execution-policy defaults, and effective values are distinct

GIWRI should not require every Ritual author to restate every generic ceiling on every command Summon.

Instead there are three layers:

1. **authored ceiling** — an optional explicit command-Summon contract value;
2. **execution resource policy** — pinned non-secret execution configuration supplying finite defaults;
3. **effective ceiling** — the actual finite value the Waking is authorized and enforced under.

The effective value, not merely the authored spelling, is what later history must be able to reconstruct.

The exact location and syntax of the execution resource policy remain an implementation-surface decision. Whatever surface is chosen must participate in the normalized/pinned effective execution configuration for the graph instance, and resume on another executor must not silently substitute that executor's local defaults for the already-resolved policy.

**[Stated 2026-09-05]** Until that surface exists, layer 2 is a build constant, and this document says so rather than leaving §4 apparently met. The wall-clock default has always been one — `DEFAULT_CEILING`, in the executor — and the STDIO slice adds a second, `DEFAULT_CAPTURE_LIMIT`, beside it. Both carry exactly the same exposure: a history explained by a *later* binary would read that binary's constant if the effective value were not recorded. It is recorded, on every Waking's envelope, which is what layer 3 exists for and what makes the constant an acceptable interim answer rather than a silent one. What is not yet met is that a *pinned policy* rather than a build supplies the default; that stays open, and the two constants are the whole of the debt.

A host may refuse work it cannot safely admit. It may not rewrite the resource ceilings and then record the attempt as if the authored/pinned contract had been honored.

---

## 5. Retry, revenance, reuse, and resource-ceiling changes

A retry is another physical Waking of the **same Activation**. It therefore retains the exact effective resource ceilings of that Activation's attempt contract.

```text
Activation A
    immutable resolved inputs = X
    effective resource ceilings = R

    Waking W0 -> retryable failure
    Waking W1 -> retry

W1 uses R again
```

A retry that quietly receives more memory, more CPU time, or a longer wall-clock ceiling is not a faithful retry of the same execution contract.

Changing the effective resource ceilings is an explicit execution change. Depending on the future control/treatment surface, that may be represented as a new Activation, a new definition/configuration revision, or a declared intervention. It must not be smuggled into ordinary retry.

A revenant Activation resolves its current execution contract in the ordinary way from the pinned definition/configuration that governs that visit.

Exact substitution/reuse likewise evaluates compatibility against the effective execution contract. A prior result obtained under materially different resource ceilings must not be treated as automatically equivalent merely because command and input bytes match.

**[Stated 2026-09-05]** What the envelope carries today is what the reuse key can carry today, and the two are held to the same list rather than to an aspiration. The **effective wall-clock ceiling** is recorded on every Waking's envelope and is a member of the reuse key: two Activations whose only difference is a ceiling are two different execution contracts and never substitute for one another. Memory and CPU ceilings are **not** yet in either, because no `EffectiveResourceCeilings` value exists to record them; when they join the envelope they join the key by the same rule, and this section is where that follows from. The intervening state is honest rather than silently permissive: a ceiling the envelope cannot state is a ceiling the key cannot claim to have compared.

**[Stated 2026-09-05]** The one-way STDIO boundary settles which of its facts that constraint reaches, before any substitution exists to get it wrong. **Inside** the reuse contract: the stdin value the payload read, and each stream slot with its effective ceiling. Those are process-visible — a payload told different bytes on its standard input is a different execution, and a payload whose output was cut at a different ceiling produced a different value or failed to produce one. They therefore appear on the Waking's `EnvelopeSummary`, which is the process-visible execution contract and the future exact-reuse key. **Outside** it: `diagnostic_capture` and `EvidenceRetention`. Both are retention decisions rather than execution ones, and they are orthogonal to substitution for a structural reason rather than a convenient one — only *resolved* results substitute, and a resolved Waking's diagnostic fragments are dropped. What retention actually narrows is whether an `evidence-from` edge can be satisfied later, which is a dataflow question about a failed producer, not an identity question about a successful one. Consequently the envelope records only whether each stream was **captured** by a slot and under what ceiling, never which retention policy was in force; that fact lives on the Waking's result, beside the evidence it governs.

Effective resource-ceiling values also participate in the effective Waking fault locus: changing a ceiling may expose or hide failures, timing behavior, allocation strategies, process topology, or other observable execution behavior.

---

## 6. Configured ceilings, observed usage, and terminal facts are separate

The configured ceiling is authoritative execution policy. Observed usage is evidence.

A Waking may therefore retain the effective resource ceilings it was authorized under; terminal outcome/failure classification; a typed resource-ceiling-exceeded fact when the enforcement backend can establish that cause; and optional resource observations where a backend can measure them truthfully.

Live counters, kernel accounting files, process statistics, or periodic samples are not resumable workflow state. They may be observed for telemetry and later analysis, but GIWRI resumes from durable graph facts rather than from a resource-usage stream.

GIWRI also must not infer a resource-limit cause from application prose. A command writing "out of memory" to stderr is evidence from the command, not proof that GIWRI's configured ceiling caused the failure. Where an enforcement mechanism cannot distinguish "limit hit" from another failure mode, GIWRI records only the weaker fact it can establish.

**[Stated 2026-09-05] A breach outranks whatever the wait saw.** When the engine ends a Waking because its capture ceiling was exceeded, the recorded outcome is the *breach*, not whatever exit status or signal the process group produced on its way down. The group was ended for the breach, so the exit is GIWRI's own doing, and reporting it as the payload's exit code or as a signal would attribute the engine's decision to the command. This is the rule the in-repo provider transport already applies to its own bounded reader, applied here for the same reason.

One consequence is mechanical and is stated so nobody has to rediscover it: the reader **keeps its read end open until the process group has ended**. A reader that closed early would leave the payload writing into an endpoint with no reader, and the payload would take `SIGPIPE` — turning "GIWRI stopped reading" into a recorded `Signalled(13)` that looks like the command's own fault. Holding the descriptor until the group is gone is what makes the breach the only fact that gets recorded.

**[Stated 2026-09-05] A breach is the fact of one stream.** Each stream slot carries its own effective ceiling, so the stream that exceeded its ceiling is the stream that breached, and no other. The group is ended for that breach and every stream of the attempt ends with it, but a neighbour that stayed under its own ceiling is recorded as what it said: complete when it had already reached its own end, incomplete when the engine's give-up cut it off, and in neither case breached or truncated. Recording one stream's excess against another would misattribute a durable fact to a stream that behaved.

---

## 7. Per-Waking ceilings are not execution-machine concurrent-admission limits

Three scopes must remain distinct:

- **graph cardinality** — how many semantic Activations/Wakings exist or become eligible;
- **`EffectiveResourceCeilings`** — the finite generic machine-resource ceilings applying to one physical Waking;
- **execution-machine admission limits** — later hard operational limits on how much simultaneous work one machine/host will admit.

This document defines only the second scope.

A graph with 20,000 eligible Wakings is semantically valid merely because its cardinality is large. Finite ceilings on each individual Waking do not answer how many of those Wakings should run concurrently. Conversely, a machine concurrency limit cannot substitute for bounding each Waking individually.

> **Per-Waking resource ceilings bound one physical Waking. They do not specify, reserve, or reason about concurrent machine admission.**

> **Hard simultaneous-execution limits belong to the execution machine/host, not to a workflow, Waking envelope, or Servitor identity.**

The later concurrency design begins only after the single-Waking `EffectiveResourceCeilings` vocabulary, enforcement, durable provenance, retry/reuse behavior, and conformance obligations in this document are fully defined and implemented. It must be designed together with Servitor scheduling policy: a Servitor/coordinator may decide where to propose eligible work, but the execution machine must enforce its own admission limit, including when execution is remotely managed or multiple schedulers can target the same host.

No workflow-level hard concurrency ceiling is frozen here, and a Waking is not a machine-capacity reservation. This work must not pre-design worker pools, resource requests, reservations, bin-packing, aggregate capacity, queue limits, mapped-work throttling, or remote scheduling leases.

---

## 8. Initial generic resource vocabulary is mechanism-gated

The Linux sandbox already carries mechanism-level `setrlimit` slots for CPU seconds, address-space bytes, maximum single-file size, open descriptors, process count, and core-file bytes. Wall-clock timeout is enforced separately by the Waking supervisor.

Those mechanism names are **not automatically the public semantic vocabulary**. Before freezing authored keys or claiming portable meanings, the implementation plan requires a mechanism-truth spike against real payloads, descendants, threads, signals, and both sandboxed and explicitly weak/unsandboxed execution.

The initial candidate semantic dimensions are therefore:

- wall-clock time — already mandatory and enforced;
- CPU time;
- address-space size;
- maximum single-file size;
- open-file count;
- process/task proliferation;
- core-file production as an engine hardening policy, likely fixed at zero rather than workflow-authored.

Two bounded-work holes must be closed before the first complete implementation can claim that one Waking's filesystem/capture consumption is finite:

- **maximum single-file size is not a filesystem-footprint ceiling.** `RLIMIT_FSIZE` can bound one file while a payload creates arbitrarily many files below that limit. R0 must establish a truthful whole-Waking bound for writable execution storage — including declared writable scopes, scratch, and `/tmp` as applicable — and must account for both byte growth and file/entry proliferation, or refuse to claim those resources are bounded.
- **engine-owned STDIO capture is resource consumption caused by the Waking.** ~~Any enabled stdout/stderr capture therefore has a finite effective byte ceiling.~~ **[Closed 2026-09-05.]** Every stdout/stderr capture now has a finite effective byte ceiling, and the ceiling is enforced rather than observed: the engine creates the endpoint, holds the read end, and drains it with a bounded reader that reads at most `limit + 1` bytes, so a semantic capture cannot be truncated into success and a payload cannot outrun the bound. Exceeding it terminalizes as `execution_failed/stdio_capture_limit_exceeded`. Diagnostic capture keeps a bounded head-and-tail fragment stating that it is incomplete, without changing the underlying terminal disposition. The admitted overshoot is stated rather than hidden: the reader stops after `limit + 1` bytes, and the payload may additionally have written up to one pipe buffer (64 KiB by default on Linux) that the engine reads and discards while ending the group. Nothing beyond that is admitted, and nothing beyond `limit` is ever retained. The aggregate writable-storage hole above remains open; this bullet does not close it.

These dimensions need not be enforced by `setrlimit`. `EffectiveResourceCeilings` is the semantic contract; kernel limits, bounded filesystems/quotas, capture-store limits, and other mechanisms are implementation adapters whose actual scope must be measured.

The spike may narrow or rename that set where the mechanism cannot support the claimed scope honestly. In particular, GIWRI must not label an address-space ceiling "memory" unless the enforcement backend actually provides the memory semantics the public field claims.

A later cgroup-v2 backend may provide stronger whole-Waking CPU, memory, PID/task, and I/O semantics and accounting. That strengthens enforcement of the same `EffectiveResourceCeilings` sub-component; it does not create a second resource ontology or imply any workflow-concurrency semantics.

---

## 9. Executor enforcement and the weak/unsandboxed path

"Every Waking" includes Wakings executed through the explicitly selected weak/unsandboxed bootstrap path.

A weak Runtime realization may truthfully describe ambient userspace. An explicitly unsandboxed execution may truthfully describe weaker filesystem/process isolation. Neither fact grants permission to ignore a resource contract while claiming it was enforced.

For every effective resource-ceiling dimension, an execution backend must either enforce the resolved ceiling with the semantics GIWRI records, or refuse before payload launch and explain that the required resource ceilings cannot be established.

There is no silent best-effort mode for a ceiling that participates in the effective execution contract.

**[Implemented 2026-09-05]** STDIO capture is the first ceiling to exercise that refusal in code. The transport a capture is enforced through — the engine-created endpoint, its read end, and the ephemeral file a stdin value is materialized into — is established **before** the payload is launched. If any of it cannot be established, the Waking never spawns anything and terminalizes with the registered detail code `capture_unenforceable`, which asserts exactly that no payload process ran. It is deliberately not `spawn_failed`, which asserts a spawn was attempted, for the same reason `secret_unresolved` is not: preserving "the payload never launched" is the whole point of the code.

---

## 10. Persistence and explanation

`EffectiveResourceCeilings` is the resource-ceiling sub-component of the Waking's effective execution envelope and retained execution provenance.

History must be able to answer what ceilings were explicitly authored; what defaults came from pinned execution resource policy; what effective finite resource ceilings the Waking actually ran under; which executor/backend enforced it; whether a terminal resource-limit fact was established; and what usage observations, if any, were retained.

**[Implemented 2026-09-05]** The Waking's `EnvelopeSummary` accordingly gains one member per stream. Each states whether that stream was **captured** — claimed by a semantic slot — and, when it was, the effective byte ceiling it was enforced under; a stream no slot claimed is recorded as **uncaptured**. Those two facts and no others: the envelope is the process-visible execution contract, and which retention policy governed an unclaimed stream is not something the process could observe. The retention disposition, the completeness of each capture, and the content identities of whatever was kept live on the Waking's result beside the evidence they describe, where a reader looking for evidence will already be.

The exact record fields may evolve with the implementation plan, but later `why`/analysis must not need to read a current build's private default constants to explain a historical Waking.

This follows the same law already implemented for wall-clock timeout: effective execution policy is recorded as history, not reconstructed from whatever defaults a later binary happens to ship.

---

## 11. V1 conformance obligations

The first complete `EffectiveResourceCeilings` implementation must prove at minimum:

1. every Waking has a finite effective wall-clock ceiling;
2. every additional resource dimension admitted to the active V1 resource-ceiling set resolves to a finite effective ceiling before launch;
3. omitted Summon authoring resolves from pinned execution policy rather than ambient executor defaults;
4. an explicit authored ceiling survives normalization/elaboration into the effective Waking envelope;
5. retries preserve the exact `EffectiveResourceCeilings`;
6. changed resource ceilings are not silently treated as the same execution contract for exact substitution;
7. an executor unable to enforce a required ceiling refuses before payload launch;
8. resource-limit outcomes are typed only where the backend can establish them;
9. sandboxed and explicitly weak/unsandboxed paths are truthful about enforcement;
10. `why` can explain authored/default/effective values from retained facts;
11. no execution-machine concurrency/admission semantics are introduced by this work, and no per-Waking field acquires machine-capacity meaning;
12. ~~enabled STDIO capture has finite effective byte ceilings, with semantic overflow failing rather than truncating into a semantic value;~~ **[Discharged 2026-09-05.]** Every capture has a finite effective ceiling; the ceiling is enforced by a bounded reader rather than measured afterwards; a semantic overflow terminalizes `execution_failed/stdio_capture_limit_exceeded` and produces no value; a transport that cannot be established refuses before launch with `capture_unenforceable`; and each effective ceiling is recorded on the Waking's envelope so no later binary's constants are needed to explain it;
13. writable filesystem growth is bounded at whole-Waking scope rather than being misrepresented by a per-file `RLIMIT_FSIZE` alone;
14. no API/model/provider-specific economic vocabulary enters `EffectiveResourceCeilings`.

The implementation sequence is tracked in [`../agent-plans/2026-09-03-waking-resource-ceiling-plan.md`](../agent-plans/2026-09-03-waking-resource-ceiling-plan.md).
