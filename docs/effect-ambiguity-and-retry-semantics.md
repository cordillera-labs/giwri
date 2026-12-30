# Effect ambiguity and retry semantics

**Status:** normative architecture companion for effectful Waking recovery  
**Scope:** arbitrary-shell Summons, broad external-effect authority, ambiguous post-launch recovery, and the `ambiguous_retry` policy  
**Non-goals:** inspecting shell-command internals, defining a closed external-operation taxonomy, providing generic exactly-once execution, or replacing ordinary retry policy

This document refines the generic effect-ambiguity discussion in the persistence/schema requirements. Where earlier wording implies that GIWRI must identify or classify a concrete external operation performed by arbitrary shell code, this document is authoritative.

The central boundary is:

> **GIWRI knows what external authority it granted to a Waking. It does not know what arbitrary code did with that authority.**

A Summon may execute an arbitrary shell command. Its effective Waking effect authority may therefore be broad, such as Runtime-granted network access or a future typed hardware/device/service interface. GIWRI does not inspect the process deeply enough to determine that it performed one specific semantic operation such as `create-cloud-resource`, `send-message`, `charge-card`, or `write-device-state`.

Consequently, V1 does not require a closed external-operation vocabulary, per-operation runtime identity, or engine inference of idempotency from program behavior.

---

## 1. Ambiguous state is narrow

The ordinary crash-consistency model already defines the ambiguous Waking state:

```text
Waking exists
WakingResult absent
```

The Waking was durably authorized before user code could be spawned, but GIWRI never recorded a terminal result. Because process launch and authoritative persistence cannot be one atomic operation, recovery must conservatively assume that the process may have executed.

This is the only state governed by `ambiguous_retry`.

> **Known Waking outcomes use ordinary retry policy. Missing Waking outcomes use `ambiguous_retry`.**

A recorded timeout, non-zero exit, contract failure, resource failure, declared outcome, or other terminal `WakingResult` is not an ambiguous Waking merely because the process may have interacted with external reality before termination. Once a terminal result is authoritative, the existing retry policy governs whether another Waking is eligible.

`ambiguous_retry` therefore does not replace retry eligibility, retry budgets, or retry outcome classes.

### 1.1 Provider ambiguity is a different state and this policy never governs it

Obtaining a Runtime realization is externally observable engine work with its own authority record, so there is a second interruption shape that looks superficially like the one above:

```text
RuntimeResolution exists
RuntimeResolutionResult absent
```

That is an **ambiguous provider operation**, not an ambiguous Waking, and the distinction is mechanical rather than terminological. A Waking is forbidden until a successful `RuntimeResolutionResult` exists, so a resolution with no result *proves* no workflow payload ran. There is nothing for a policy about replaying user code to be about.

> **`ambiguous_retry` governs a Waking with no `WakingResult`. It is never consulted about a RuntimeResolution with no `RuntimeResolutionResult`.**

Each provider adapter instead carries its own replay argument, and must establish it rather than assert it — [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md) §3.1's fifth ordering law. The OCI provider landed in Milestone 2.2 satisfies that without qualification, and the argument is structural: every write on its path is either content-addressed and verified or a local tree destroyed and rebuilt, so an interrupted resolution may be retried by re-running the identical operation. What such a retry may *not* be assumed to reproduce is the digest: re-resolving a deliberately mutable source may truthfully return a different realization than the interrupted attempt was acquiring, and the Waking that follows records the result it actually used. Replay safety is not digest stability. The Nix provider landed in Milestone 2.3 makes the same kind of argument and states its own limit while making it: Nix's store is content-addressed and its installation converges under Nix's own semantics, and a substitution terminated by `SIGKILL` was measured to replay by the ordinary path onto the identical output with no reconciliation step. Two shapes are therefore kept apart from an ordinary failure because neither refused anything — a tool terminated by a signal, and a tool still running at the engine's own invocation ceiling and ended there — and both replay by that ordinary path. What is openly unmeasured is Nix's behaviour after a long *local build* is killed, which is a claim about Nix that no GIWRI-side test can make; `DEFERRED.md` carries it rather than an assumption standing in for it. A provider that cannot make an argument of this kind surfaces its ambiguous resolution for explicit reconciliation — never by borrowing this policy.

---

## 2. `ambiguous_retry` is a closed Summon-level policy

The policy has exactly two values:

```text
ambiguous_retry = safe
ambiguous_retry = unsafe
```

It applies to the Summon/effective execution contract as a whole rather than to an inferred external operation performed inside the command.

### `safe`

`safe` means:

> **If a prior Waking for this unresolved Activation is ambiguous because no `WakingResult` became authoritative, GIWRI may automatically create another Waking under the ordinary recovery/retry limits.**

This is an assertion by the workflow author about replaying the entire Summon with the same resolved semantic inputs after an unknown prior outcome.

GIWRI does not need to know why replay is acceptable. The command may be naturally idempotent, may use an external deduplication mechanism, may reconcile external state internally, or may simply have duplicate effects that the workflow author considers acceptable.

**Fail-fast group members after a stop (2026-11-27).** One case is not replayed. When a fail-fast concurrency group has recorded a `GroupStop` for a member's group occurrence, a launched member Waking with no authoritative result is fenced and closed `cancelled { started: true, outcome: unknown }`, with no artifacts, rather than replayed ([consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) §4.8). Without a `GroupStop`, a fail-fast member follows this section exactly like any other Activation. A Summon whose effective policy is `unsafe`, and any Publish, cannot be in a fail-fast group, so every member this applies to is `safe`. A Summon with external-effect authority is therefore admitted only when it declares `ambiguous_retry = "safe"` (2026-12-26): a stop leaves the same unknown about external change as a crash, so one declaration answers for both. It accepts that the Waking may be abandoned partway, whether or not another follows.

### `unsafe`

`unsafe` means:

> **If a prior Waking for this unresolved Activation is ambiguous because no `WakingResult` became authoritative, GIWRI must not automatically create another Waking merely by assuming the prior process did not execute.**

The Activation remains unresolved until explicit recovery/reconciliation policy or operator action determines how to proceed.

The engine must preserve enough evidence to explain which Waking became ambiguous and which effective `ambiguous_retry` policy prevented or permitted automatic replay.

---

## 3. Defaults follow declared external authority

The default is derived from whether the effective Waking contract grants authority capable of causing externally observable change outside GIWRI's private dataflow state.

```text
no Waking external-effect authority
    -> ambiguous_retry = safe

one or more Waking external-effect authorities
    -> ambiguous_retry = unsafe
```

The authority model is defined by [`effect-authority-semantics.md`](effect-authority-semantics.md). In the currently implemented vocabulary, capabilities live exclusively on the named Runtime definition a Summon selects, and `network` is effect-capable. Elaboration resolves the Runtime first, so the default is derived from the effect-capable capabilities of that exact resolved Runtime definition.

There is no filesystem `effect` binding in the settled model. When future typed effect interfaces are introduced — for example selected hardware, sockets, service/process channels, or IPC adapters — they join the same effective Waking effect-authority set. Each interface must define its own delivery/enforcement contract; POSIX pathname or file-descriptor representation does not make it a filesystem scope.

The workflow author may explicitly override the default on the Summon.

The reason is mechanical rather than interpretive. With no external-effect authority, non-authoritative mutable process state is confined to the Waking's private execution view and can be abandoned before another Waking is created. Once external mutable authority is granted, GIWRI cannot determine what arbitrary code may already have changed before observation was lost.

> **Private execution is replayable by construction. External mutation is replayable only by declaration.**

The existence of any effect-capable authority makes the conservative default `unsafe`; GIWRI does not attempt to infer which granted interface the process exercised or what semantic operation it performed before a crash.

Engine-side Publish and RuntimeResolution are separate authority-bearing operations with their own attempt/result and ambiguity semantics. They do not become Waking effect authority merely because they may cause external change.

---

## 4. Ordinary retry remains ordinary

An effectful Summon may still use normal retry policy: its authored `retry` key, which names the known failures that another Waking may follow and how many Wakings the Activation may have in all ([`authored-surface-schema.md`](authored-surface-schema.md)).

For example:

```text
Waking W0
    -> authoritative timeout WakingResult

retry policy
    -> timeout is retryable

Waking W1
    -> executes normally
```

This behavior is coherent even when `ambiguous_retry = unsafe` because the first Waking has a known authoritative terminal result. The author has already declared the ordinary retry policy over that known result class.

By contrast:

```text
Waking W0 recorded
GIWRI / OS / machine fails
no WakingResult
```

has no terminal result class for ordinary retry policy to evaluate. Only the effective `ambiguous_retry` policy answers whether automatic replay is permitted.

A replay of an ambiguous Waking is an attempt like any other, so it counts toward the total `retry` permits. The total does not decide whether the replay runs. When the last permitted attempt is itself ambiguous and the effective policy is `safe`, it is replayed, and whatever the replay comes to settles the Activation.

Thus the two policies are orthogonal:

```text
ordinary retry policy
    -> what to do after a known WakingResult

ambiguous_retry
    -> whether replay is permitted after an authorized Waking has no WakingResult
```

---

## 5. Ambiguity should be exceptional

An ambiguous Waking is not an expected ordinary workflow outcome. In a correctly functioning engine, ordinary process failures still produce authoritative `WakingResult`s.

Ambiguity should arise only when the observation/record path itself is disrupted, for example by:

- GIWRI process failure or forced termination;
- operating-system or kernel failure;
- power loss;
- machine loss;
- catastrophic authority-store/storage failure;
- remote executor loss before its terminal observation becomes authoritative.

These cases belong prominently in GIWRI crash-injection and recovery conformance tests. Ordinary Ritual fault injection should not manufacture engine transaction/provenance corruption merely to exercise `ambiguous_retry`.

---

## 6. No generic exactly-once claim

`ambiguous_retry = safe` is not a claim that GIWRI provides exactly-once external mutation.

It means only that the workflow author permits another execution after an unknown prior outcome. Any deduplication, idempotency, reconciliation, or duplicate-tolerance mechanism that makes this safe belongs to the command/external system or to higher-level workflow logic unless GIWRI later gains a concrete typed integration that can enforce stronger semantics.

Similarly, `ambiguous_retry = unsafe` does not prove that an external effect occurred. It records that GIWRI cannot safely infer that it did not occur.

> **Unknown is not failed. Safe to replay is not exactly once.**

---

## 7. Interaction with continuation divergence

Ambiguous retry is local recovery policy within one continuation. It does not introduce distributed locking or prevent independent replicas from resuming the same earlier recorded frontier.

Two replicas may independently create sibling `ExecutionContinuation`s and later produce divergent effectful histories. Their eventual convergence remains a reconciliation/selection problem under the existing continuation model.

> **Crash consistency is local ordering. Continuation divergence is later reconciliation.**

---

## 8. Conformance requirements

The first implementation should include at least these cases.

### AR-01 — Default safe without effects

A Summon selects a Runtime declaring no effect-capable capability. GIWRI crashes after recording a Waking but before recording a `WakingResult`.

Requirement: effective `ambiguous_retry` is `safe`; recovery may abandon/fence the incomplete private Waking and create another Waking subject to ordinary recovery/retry limits.

### AR-02 — Default unsafe with effects

A Summon selects a Runtime declaring `network`, and does not explicitly set `ambiguous_retry`. GIWRI crashes after recording a Waking but before recording a `WakingResult`.

Requirement: effective `ambiguous_retry` is `unsafe`; automatic replay is blocked and the Activation remains unresolved pending explicit recovery/reconciliation. `giwri check` reports the Summon beforehand (`unstated_ambiguous_retry`), and the refused resume names it.

### AR-03 — Explicit safe override

A Summon whose effective external-effect authority is non-empty explicitly sets:

```text
ambiguous_retry = safe
```

Requirement: an ambiguous Waking may be followed automatically by another Waking under ordinary recovery/retry limits. Provenance retains the explicit policy that authorized replay.

This holds for every `safe` Activation except a fail-fast group member after its occurrence's `GroupStop`, which is closed `cancelled` instead (§2, `safe`).

### AR-04 — Explicit unsafe override without effects

A Summon selecting a Runtime with no effect-capable capability, explicitly sets:

```text
ambiguous_retry = unsafe
```

Requirement: the explicit declaration wins over the default and automatic replay is blocked. GIWRI does not silently reinterpret the author's stronger policy merely because the sandbox would normally make replay mechanically safe.

### AR-05 — Known result bypasses ambiguous policy

An effectful Summon has `ambiguous_retry = unsafe`, but Waking W0 records a retry-eligible terminal `WakingResult`.

Requirement: ordinary retry policy alone decides whether W1 may be created. `ambiguous_retry` is not consulted because the prior outcome is known.

### AR-06 — Missing result is never converted to known failure

An effectful Waking is recorded and then observation is lost before any `WakingResult` becomes authoritative.

Requirement: recovery does not synthesize `execution_failed`, `timeout`, or another terminal result merely to make ordinary retry policy applicable. The Waking remains ambiguous and `ambiguous_retry` governs replay permission.

**[Stated 2026-09-05]** An ambiguous Waking may leave a `StdioFragment` behind, and that record changes nothing here. It exists when the engine was alive to write it — the payload ended and its outcome could not be observed — and it holds whatever the bounded readers had. It is **diagnostic only**: it does not establish that the command completed, does not populate an output slot, does not prove or disprove an external effect, does not resolve the ambiguity, and does not alter the effective `ambiguous_retry` decision. A history with the fragment and a history without it authorize exactly the same replay, and recovery does not read it. Its size, its final line, and its apparent completeness are all equally unable to promote a Waking to a known outcome, which is AR-INV-08 applied to bytes rather than to authority. A Waking lost to the engine's own death leaves no fragment at all, and that absence is likewise not evidence of anything.

---

# Normative invariants

- **AR-INV-01:** GIWRI does not infer the semantic external operation performed by an arbitrary shell command.
- **AR-INV-02:** `ambiguous_retry` is a closed `safe` / `unsafe` policy over the whole Summon/effective execution contract.
- **AR-INV-03:** `ambiguous_retry` applies only to a recorded Waking lacking an authoritative `WakingResult`. A `RuntimeResolution` lacking a `RuntimeResolutionResult` is provider ambiguity governed by the provider adapter's own replay argument, never by this policy.
- **AR-INV-04:** Known Waking outcomes remain governed by ordinary retry policy.
- **AR-INV-05:** The default is `safe` when no external-effect authority is declared and `unsafe` when any external-effect authority is declared. Today that authority is the effect-capable capability set of the Runtime definition the Summon resolves to; future typed Waking-effect interfaces join the same effective-authority set.
- **AR-INV-06:** Explicit `ambiguous_retry` overrides the derived default.
- **AR-INV-07:** `safe` authorizes replay after uncertainty; it does not provide or imply exactly-once external effects.
- **AR-INV-08:** `unsafe` records inability to infer replay safety; it does not assert that an external effect definitely occurred.
- **AR-INV-09:** A `StdioFragment` recorded beside an ambiguous Waking is diagnostic annotation. It never resolves ambiguity, never contributes to replay permission, and is never read by recovery; its absence is equally uninformative.
