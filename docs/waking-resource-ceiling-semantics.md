# Waking resource-ceiling semantics

**Status:** normative architecture decision; the bounded-work law is frozen, §8's first V1 resource vocabulary is closed on the R0 mechanism measurements recorded in [`execution-sandbox-isolation.md`](execution-sandbox-isolation.md), and every dimension it admits is implemented — resolved before authorization, recorded on the Waking's envelope, enforced on the sandboxed backend and recorded as not established on the explicitly unsandboxed one. V1 added no authored spelling beyond the two the surface already had (`timeout`, the slot `limit`) until 2026-12-04, when the Summon's `scratch` byte ceiling joined them, and until 2026-12-31, when `shared_memory` did (§8, §9); supplying the defaults from a pinned execution policy rather than from build constants is the one thing §4 still names as open, and it is [`../agent-plans/2026-09-06-pinned-execution-resource-policy.md`](../agent-plans/2026-09-06-pinned-execution-resource-policy.md)  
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

A command Summon may author resource ceilings beside `timeout`; today those are `scratch`, the writable-scratch byte half, and `shared_memory`, the byte half of the private `/dev/shm` (§8). Omitted ceilings are filled from pinned execution resource policy (today a build constant recorded on every envelope — §4). The Runtime the Summon selects does not narrow or extend them.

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

**[Stated 2026-09-05, revised 2026-09-06]** Until that surface exists, layer 2 is a build constant, and this document says so rather than leaving §4 apparently met. There are four, and together they are the whole of the Waking-envelope debt (provider acquisition runs under its own constants outside the envelope): `DEFAULT_CEILING` for wall time, `DEFAULT_CAPTURE_LIMIT` for a stream capture, the writable-scratch footprint's `DEFAULT_SCRATCH_BYTES`/`DEFAULT_SCRATCH_ENTRIES`, and since 2026-12-31 the private `/dev/shm`'s `DEFAULT_SHARED_MEMORY_BYTES`/`DEFAULT_SHARED_MEMORY_ENTRIES`, all four behind one resolver seam in `crates/giwri-engine/src/resource_ceilings.rs` so a pinned policy replaces them in one place rather than four. All carry exactly the same exposure: a history explained by a *later* binary would read that binary's constant if the effective value were not recorded. It is recorded, on every Waking's envelope, which is what layer 3 exists for and what makes the constant an acceptable interim answer rather than a silent one. What is not yet met is that a *pinned policy* rather than a build supplies the default; that stays open. **[Re-sequenced 2026-09-06]** Supplying layer 2 from a pinned policy is `agent-plans/2026-09-06-pinned-execution-resource-policy.md`, split from the ceilings plan so that bounded-work enforcement does not wait on a persistence and configuration design, and itself sequenced behind the instance-level record and resume path it needs (`docs/execution-identity-and-environment.md` already states the law it will implement); the writable-footprint default the ceilings plan adds joins the constants under the same interim discipline until that plan lands.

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

**[Stated 2026-09-05, revised 2026-09-06]** What the envelope carries is what the reuse key carries, and the two are held to one list rather than to an aspiration. Every dimension §8 admits is now on the envelope as one `EffectiveResourceCeilings` value, and the key digests that envelope wholesale, so all of them are compared: two Activations whose only difference is a ceiling are two different execution contracts and never substitute for one another. Memory and CPU ceilings are in neither, and will not be until a mechanism honest enough to admit them exists — §8 records that `RLIMIT_AS` is not memory and `RLIMIT_CPU` is not the Waking. Whatever dimension does join the envelope joins the key by the same rule, and this section is where that follows from. A ceiling the envelope cannot state is a ceiling the key cannot claim to have compared.

One consequence of putting the engine-policy dimensions' *enforcement status* in that value is a real change in substitution eligibility, and it is stated rather than discovered: a sandboxed Waking and an explicitly unsandboxed one with identical authored ceilings now compute different keys, because one records core-file zero as enforced and a bounded scratch as enforced (since 2026-12-03, monitored) and the other records them as not established. Before, the two agreed on a key and were kept apart only by a source-side filter. They are now kept apart by the key itself, which is the answer two replicas reach without consulting a filter — and the developer path consumes no substitution at all, which is what an explicitly weaker envelope should mean.

**[Stated 2026-09-05]** The one-way STDIO boundary settles which of its facts that constraint reaches, before any substitution exists to get it wrong. **Inside** the reuse contract: the stdin value the payload read, and each stream slot with its effective ceiling. Those are process-visible — a payload told different bytes on its standard input is a different execution, and a payload whose output was cut at a different ceiling produced a different value or failed to produce one. They therefore appear on the Waking's `EnvelopeSummary`, which is the process-visible execution contract and the future exact-reuse key. **Outside** it: `diagnostic_capture` and `EvidenceRetention`. Both are retention decisions rather than execution ones, and they are orthogonal to substitution for a structural reason rather than a convenient one — only *resolved* results substitute, and a resolved Waking's diagnostic fragments are dropped. What retention actually narrows is whether an `evidence-from` edge can be satisfied later, which is a dataflow question about a failed producer, not an identity question about a successful one. Consequently the envelope records only whether each stream was **captured** by a slot, and — in `EffectiveResourceCeilings`, once, beside every other ceiling — under what ceiling; never which retention policy was in force. That last fact lives on the Waking's result, beside the evidence it governs.

**[Stated 2026-09-05 by R0] Every admitted dimension is in-key, by placement, and there is no out-of-key class.** The reuse key digests the Waking's `EnvelopeSummary` wholesale, so a dimension placed there is in the key whether or not anyone argues for it, and every dimension §8 admits goes there as one `EffectiveResourceCeilings` value. Per dimension, and against the key's own law that it carries the process-visible contract and nothing else:

- **wall-clock time** — process-visible in the crudest way: the payload either finished or was killed. Already in the envelope and already in the key.
- **stdout and stderr capture bytes** — a payload whose output was cut at a different ceiling produced a different value or failed to produce one. Already in both.
- **core-file bytes, fixed at zero** — `getrlimit`-visible, and therefore in by the same rule as the others, at zero cost: it is one engine constant every substitution source shares, so digesting it changes no substitution decision. If it ever becomes authored or host-variable it is already where it must be.
- **private `/dev/shm`** — **[Added 2026-12-31]** its bytes, entries and status are envelope members, so a Summon that asks for another size is another contract. A Waking recorded before it existed states none of the three and reads as having had no `/dev/shm`; stating only some is refused. The reuse-key layout moved to 7 with it, so nothing recorded without one is substituted for a Waking that has one.
- **engine-provided writable-scratch footprint** — **[Revised 2026-12-03, disk-backed]** the surface is now a per-Waking directory on disk bounded by the engine's watchdog rather than a tmpfs, and its status is `monitored` with the poll interval beside it (§8, §9); the status and the interval are envelope members like every other, so a tmpfs-era Waking and a disk-era one never share a key, and `REUSE_KEY_LAYOUT` advanced to 5 besides because `statfs` on `/tmp` answers differently. **[Widened 2026-12-03]** the one engine-provided scratch surface now backs both the payload's `/tmp` and its home `/home/giwri`, staged once and bound at both, so one recorded bound covers the two together. Process-visible as the point at which writes begin failing, and host-variable by construction, so it is in-key for reasons rather than by default. **[Narrowed 2026-09-06]** The dimension governs the payload's `/tmp` scratch, which the engine mounts; it was admitted on 2026-09-05 as *whole-Waking*, and the seventh review of the ceilings plan found that name outran every available mechanism — host-backed writable scopes are bind mounts onto real filesystems and take no bound — so the name now says what the number governs, and host-backed scope growth is the open hole §11 item 13 keeps.

The body-resident precedent was considered and not followed. `effective_uid` and `effective_gid` sit on the Waking body and are omitted from the key on constancy reasoning; following that here would split one sub-component across two record locations, which §1 and §10 describe as one. "Engine hardening" is not an exemption anywhere in the key's reasoning and must not be written as one — which is exactly why §8 requires any `setrlimit` slot an executor applies without admitting it to be a fixed engine constant identical for every Waking. A ceiling that varies and is not in the envelope would let one Waking substitute for another it never matched.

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

## 8. The first V1 resource vocabulary, closed on measurement

**[Closed 2026-09-05 by R0.]** The Linux sandbox carries mechanism-level
`setrlimit` slots for CPU seconds, address-space bytes, maximum single-file size,
open descriptors, process count, and core-file bytes. Wall-clock timeout is
enforced separately by the Waking supervisor, and enabled STDIO capture by an
engine-side bounded reader.

Those mechanism names were never automatically the public semantic vocabulary,
and the measurements say most of them cannot be. Each was measured against a real
kernel — `crates/giwri-sandbox/tests/resource_ceiling_mechanisms.rs`, with the
results tabulated in
[`execution-sandbox-isolation.md`](execution-sandbox-isolation.md) — and judged
against one question: does this mechanism bound *the Waking*, or something
narrower that a Waking-scoped public name would misdescribe?

### Admitted

| Dimension | How it is set | Enforced by |
| --- | --- | --- |
| **wall-clock time** | authored `timeout`, else the pinned execution-policy default (today a build constant — §4) | the Waking supervisor: whole-Waking on the namespace backend, process-group only on the unsandboxed one |
| **stdout capture bytes** | authored slot `limit`, else the pinned default (§4) | the engine's bounded reader |
| **stderr capture bytes** | authored slot `limit`, else the pinned default (§4) | the engine's bounded reader |
| **core-file bytes** | fixed at zero by the engine; never authored | `RLIMIT_CORE` |
| **engine-provided writable-scratch footprint** — bytes and entries | **[Revised 2026-12-04]** bytes: authored per Summon as `scratch`, else the pinned execution-policy default (today a build constant — §4); entries: pinned execution policy only, never authored, because the entry bound also caps what one watchdog walk costs (below) | **[Revised 2026-12-03]** the engine's scratch watchdog over the Waking's own disk directory, `<state dir>/scratch/<waking>/`, whose `tmp/` and `home/` the helper binds at `/tmp` and `/home/giwri`: every `scratch_poll_ms` it walks the tree no-follow, counting allocated bytes (`st_blocks × 512`, a hard link's blocks once) and entries, and past either half it stops the Waking through the same stop request a group stop uses, which terminalizes `execution_failed/scratch_limit_exceeded`. **[Revised 2026-12-25]** A tree part of which stays closed to the walk for five polls running is stopped too, as `execution_failed/scratch_unmeasurable` (§9). Recorded as `monitored`, never `enforced`, because a write between two polls can pass the bound before the stop lands (measured below). Before 2026-12-03 this was `size=`/`nr_inodes=` on a tmpfs, which held the bound exactly but pinned up to the whole footprint in host memory per Waking. A directory that cannot be created refuses before the payload with `spawn_failed`; the explicitly unsandboxed backend records the dimension as not established (§9). The root tmpfs still takes a fixed helper bound plus a per-node `from_file` `/dev` grant as hardening, not as the dimension, verified after the mount and refused at the `root-tmpfs` step when the kernel did not take it. Host-backed writable scopes are outside the dimension (no mechanism; §11 item 13). The engine-owned capture spill is accounted separately: each stream's spill is bounded by that stream's ceiling, so a Waking's total spill is at most the two stream ceilings summed — finite, and already on the envelope — but `ByteLimit` has no upper bound, so that sum is bounded by author choice alone until an operator hard maximum exists |
| **private `/dev/shm`** — bytes and entries (**[Added 2026-12-31]**) | bytes: authored per Summon as `shared_memory`, else 64 MiB; entries: 4,096, never authored | `size=` and `nr_inodes=` on a tmpfs the helper mounts for this Waking alone, read back and refused at the `shared-memory` step when the kernel did not take them. Recorded as `enforced`; `not_established` on the unsandboxed backend, whose payload sees the host's own |

Core-file bytes is admitted as an engine constant rather than an authored key
because the measurement confirmed the leaning this document already had: at zero
the dump is suppressed before `core_pattern` is consulted, the crash signal is
unchanged, and no value a workflow could choose changes anything the Waking can
observe. It is hardening with no authoring surface, and it is retained on the
envelope for the reason §10 gives, not because an author could vary it.

**[Added 2026-12-31]** `/dev/shm` is in memory although scratch left it. Scratch
moved to disk because each running Waking could pin 1 GiB. This surface pins at
most 64 MiB unless its author asks for more, and only what is written; on disk it
would be `monitored` rather than `enforced`, and older C libraries refuse a
`/dev/shm` that is not a tmpfs (`execution-sandbox-isolation.md`). Past the bound
a write fails with "no space left on device" (`ENOSPC`), and touching a mapped
page the tmpfs cannot supply ends the process with a bus error (`SIGBUS`). The
kernel tells the payload and not the engine, so no detail code names this
ceiling: the attempt ends however the payload ended, and raising `shared_memory`
is the remedy for either symptom.

The scratch footprint entered the vocabulary on 2026-09-05 as a *named
obligation* rather than as a measured mechanism, because R0 could reach no host
that would grant the mount authority a bounded tmpfs needs. It was measured on
2026-09-06 on a host that would, and it is now built: the helper mounts the
payload's `/tmp` under the recorded bound and refuses before the payload when the
kernel will not take it. It is one part of the bounded-work hole §11's item 13
names, and this section closes only that part; the other parts — host-backed
writable scopes, and engine-owned spill under an author-chosen `ByteLimit` — have
no mechanism in this vocabulary at all.

**[Revised 2026-12-03]** The tmpfs held the bound exactly, and it held it in host
memory: every running Waking could pin up to `DEFAULT_SCRATCH_BYTES` of RAM that
no `RLIMIT_AS` charged to it, which is the opposite of what running many agents
at once needs. The owner's decision was an engine watchdog over a disk directory
rather than a kernel quota, a loop device or a project quota, and it is built:
each sandboxed Waking's scratch is `<state dir>/scratch/<waking>/`, created
through the anchored engine-private creation path so it is always on the state
directory's own filesystem (a reflink out of it stays possible), held under an
exclusive advisory lock for the Waking's life, removed on every terminal path as
part of the recorded cleanup fact, and swept once per executor when no live
Waking holds it. The explicit, per-command `invoke` or `resume`
`--retain-scratch-on-limit` debugging option is the sole exception: when that
Waking's watchdog stops it, as `scratch_limit_exceeded` or
`scratch_unmeasurable`, the engine releases the lock, leaves the directory at the same path, and records cleanup as `retained`.
All successes and other terminal outcomes still remove scratch. Retained scratch
is not harvested into CAS or treated as workflow output; later sweeps may remove
it once no live Waking holds it. The watchdog runs on an engine thread for the life of the
payload; the alternative, a helper-side thread, would cost the same walk inside
the namespace and need a new report kind to say why it stopped, so the engine is
where it lives.

What it costs and what it lets through were measured on 2026-12-03 on ext4 (the
development host's only state-directory filesystem; an AMD Ryzen 5 4600H VM
under VMware), and on 2026-12-04 on btrfs (`mercury`: Debian 13, kernel 6.12,
an Intel Core i3-4170 with 4 threads, bare metal, its home on btrfs with
`ssd,discard=async,space_cache=v2`). The two are different machines, one
virtualized and one not, so they are not a like-for-like comparison of the
filesystems; each is what that host measured, the same binaries' worth of
harness on each:

- **Walk cost at the default entry bound.** One no-follow walk of 65,536
  entries — 256 directories of 255 files, or one flat directory of 65,536 —
  took 0.58–0.86 s, median ≈ 0.63–0.66 s, warm cache, release or debug alike
  (`find -printf '%b'` over the same tree took 0.61–0.71 s, so this is the
  host's `fstatat` cost, ≈ 10 µs an entry, not the walk's). A 100-entry
  scratch took ≈ 1 ms. On btrfs (`mercury`) the same two trees took
  88–91 ms, median ≈ 88.5 ms, with `find` over the same tree at 0.10–0.11
  s, and a 100-entry scratch ≈ 0.11 ms — seven times cheaper, which is the
  host's `fstatat` (≈ 1.4 µs an entry on bare metal) rather than anything
  btrfs does. The walk stops one entry past either half of the
  bound, so its cost is capped by the bound rather than by what a payload
  made; a payload sitting just under the entry bound keeps the watchdog
  walking for ≈ 0.6 s of every 1.1 s, about half of one core, and an ordinary
  scratch costs nothing measurable.
- **Overshoot with a fast writer.** A sandboxed `dd if=/dev/zero bs=1M` into
  `/tmp`, writing ≈ 400 MiB/s, was stopped every time with
  `scratch_limit_exceeded`; the largest file observed before the stop landed
  was past the 1 GiB bound by 28–136 MiB over six runs at the chosen 500 ms
  interval. For comparison, 250 ms let 15–76 MiB through and 1 s let 13–269
  MiB through. On btrfs (`mercury`, the same writer and harness) every run
  was stopped the same way, past the bound by 62–199 MiB over six runs at
  500 ms, 57–153 MiB at 250 ms (3 runs) and 192–249 MiB at 1 s (3 runs);
  btrfs charges a written extent to `st_blocks` as it is written, so the
  byte half sees the same growth there as on ext4. 500 ms is the chosen
  `SCRATCH_POLL_INTERVAL`, and the btrfs figures do not move it: it keeps a
  fast writer's overshoot within about a fifth of the bound on both hosts
  (typically under a tenth) while halving, against 250 ms, what an
  entry-heavy scratch costs in walks; 1 s roughly doubles the overshoot on
  btrfs.

The window is one interval, plus one walk, plus the stop's own delivery; a
payload that ignores the termination request writes on through the stop grace
too. That is the overshoot the `monitored` status and its recorded
`scratch_poll_ms` say plainly.

### Measured and deliberately not admitted

The stop condition was that a variant with no honest Waking-scoped meaning is not
exposed merely because the backend enum already has a slot for it. Five do not
survive it:

- **CPU seconds.** `RLIMIT_CPU` bounds one process, summed over its threads, and
  every child starts a fresh counter. A Waking that starts N processes may spend
  N × the ceiling, so no per-Waking CPU claim can be built on it. Under the
  helper's soft-equals-hard spelling the breach is additionally an uncatchable
  `SIGKILL`, indistinguishable from the supervisor's own timeout kill — so even
  the typed limit-hit fact §6 wants could not be established from the signal.
- **Address-space bytes.** `RLIMIT_AS` bounds one process's mappings. It is not a
  memory ceiling: under a 256 MiB ceiling a payload made the host hold 320 MiB of
  tmpfs pages. Publishing it as "memory" is precisely the mislabelling this
  document forbids, and publishing it as "address space" would be a per-process
  fact wearing a per-Waking name.
- **Maximum single-file size.** `RLIMIT_FSIZE` bounds one file. It permitted 512
  individually legal files without complaint. It is not a footprint, and the
  footprint dimension above is the honest form of what an author would be
  reaching for.
- **Open-file count.** `RLIMIT_NOFILE` bounds one process's descriptor table,
  inherited descriptors included. Per process again.
- **Process/task count.** `RLIMIT_NPROC` counts every process the real user id
  owns in the user namespace, not the ones this Waking started: a ceiling of four
  refused a payload's very first spawn although it had created nothing. It is
  Waking-local only inside the helper's nested user namespace, and not at all on
  the unsandboxed path.

Not admitted does not mean not applied. The five remain available to the backend
as defense-in-depth, under one condition that follows from the reuse law rather
than from taste: a `getrlimit`-visible ceiling changes process-visible behaviour,
so any of them that an executor applies must be a **fixed engine constant
identical for every Waking**, exactly as core-file zero is, and is then in-key at
zero cost because every substitution source shares it. The moment one becomes
host-variable or workflow-authored it must join `EffectiveResourceCeilings` and
the Waking envelope first. There is no third class.

A later cgroup-v2 backend is where the CPU and memory dimensions can honestly
return: `cpu.max` and `memory.max` bound the whole Waking's process tree, which is
the scope `RLIMIT_CPU` and `RLIMIT_AS` cannot reach. That would admit new
dimensions to this vocabulary on new evidence; it does not create a second
resource ontology, and it does not retroactively make the `setrlimit` variants
mean what they never meant.

### The bounded-work holes, restated against the measurements

- **maximum single-file size is not a filesystem-footprint ceiling.** Measured:
  `RLIMIT_FSIZE = 4096` stopped one 8 KiB write at 4096 bytes and permitted 512
  separate 4096-byte files. The scratch footprint admitted above is the answer
  for the surface the engine provides, and it is built. It is not the answer for
  a host-backed writable scope, which takes no mount option and stays open under
  §11 item 13.
- **engine-owned STDIO capture is resource consumption caused by the Waking.**
  ~~Any enabled stdout/stderr capture therefore has a finite effective byte
  ceiling.~~ **[Closed 2026-09-05.]** Every stdout/stderr capture now has a finite
  effective byte ceiling, and the ceiling is enforced rather than observed: the
  engine creates the endpoint, holds the read end, and drains it with a bounded
  reader that reads at most `limit + 1` bytes, so a semantic capture cannot be
  truncated into success and a payload cannot outrun the bound. Exceeding it
  terminalizes as `execution_failed/stdio_capture_limit_exceeded`. Diagnostic
  capture keeps a bounded head-and-tail fragment stating that it is incomplete,
  without changing the underlying terminal disposition. The admitted overshoot is
  stated rather than hidden: the reader stops after `limit + 1` bytes, and the
  payload may additionally have written up to one pipe buffer (64 KiB by default
  on Linux) that the engine reads and discards while ending the group. Nothing
  beyond that is admitted, and nothing beyond `limit` is ever retained. The
  aggregate writable-storage hole above remains open; this bullet does not close
  it.

These dimensions need not be enforced by `setrlimit`. `EffectiveResourceCeilings`
is the semantic contract; kernel limits, bounded filesystems/quotas, capture-store
limits, and other mechanisms are implementation adapters whose actual scope has
now been measured rather than assumed.

---

## 9. Executor enforcement and the weak/unsandboxed path

"Every Waking" includes Wakings executed through the explicitly selected weak/unsandboxed bootstrap path.

A weak Runtime realization may truthfully describe ambient userspace. An explicitly unsandboxed execution may truthfully describe weaker filesystem/process isolation. Neither fact grants permission to ignore a resource contract while claiming it was enforced.

For every effective resource-ceiling dimension, an execution backend must either enforce the resolved ceiling with the semantics GIWRI records, or refuse before payload launch and explain that the required resource ceilings cannot be established.

There is no silent best-effort mode for a ceiling that participates in the effective execution contract.

**[Stated 2026-09-05]** Enforce-or-refuse governs every *authored* ceiling on every backend, and every dimension on the sandboxed backend. For an **engine-policy** dimension — one no author can set, today core-file bytes and the writable footprint — the explicitly selected unsandboxed backend has a third legitimate outcome: it records the dimension as **not established**, per dimension, in the envelope and therefore in the reuse key. That is not best-effort: nothing is claimed, the record says exactly what held, and it is the same answer this repository already gives for the filesystem view and network denial that path does not provide (`execution-sandbox-isolation.md`: there is deliberately no third, "degraded" sandbox kind — the kind names the envelope). The unsandboxed path exists so a developer without a usable sandbox can run a Ritual, is never selected automatically, and is excluded from reuse substitution; building enforcement machinery into it to set a core-dump constant on the developer's own machine was considered across several plan revisions and rejected. Every authored ceiling — wall clock and stream capture — is engine-enforced on both backends at the scope the record states: the wall-clock ceiling bounds the payload's process group on both, and whether that group is the whole Waking is a property of the recorded `SandboxKind`, not of the ceiling. So there is no authored ceiling the unsandboxed backend must refuse.

**[Revised 2026-12-04]** The scratch footprint's byte half became authorable (the Summon's `scratch` key, owner decision 2026-12-04), and it keeps the engine-policy treatment above rather than joining enforce-or-refuse. The dimension is still engine-established — what holds it is the engine's watchdog over a surface the unsandboxed backend does not have — so on that backend an authored value is recorded as the effective value and the dimension is recorded `not_established`, exactly as the default is. Nothing is claimed that did not hold: the record states the bound the author asked for and that nothing watched it, and the unsandboxed path stays excluded from reuse substitution. Refusing instead would make a Ritual that authors `scratch` unrunnable on the development path for a surface that path never provides at all.

**[Added 2026-12-31]** `shared_memory` is treated exactly as `scratch` is: on the unsandboxed backend an authored value is recorded and the dimension is `not_established`.

**[Revised 2026-12-03]** The sandboxed backend's scratch footprint takes a third recorded status, **monitored**: the engine watched the dimension and would have stopped the payload over it, but a write between two polls can pass the bound before the stop. It is not best-effort — the record says exactly what held, and states the poll interval beside it (`scratch_poll_ms`), so the overshoot window a historical Waking ran under is a recorded fact rather than a build's private constant. Breaching the bound is no longer an `ENOSPC` the payload may answer with any exit it likes: the watchdog stops the Waking itself and it terminalizes under its own registered detail code, `scratch_limit_exceeded` under `execution_failed`, the only mechanism that knows why it stopped. **[Revised 2026-12-25]** A directory the payload closes to its own owner cannot be counted into. What the walk can read is held to the bound at every poll all the same, and a breach there is `scratch_limit_exceeded` at once. If part of the tree is closed on five polls running, the watchdog stops the Waking under a second code, `scratch_unmeasurable`: nothing was seen past the bound, but nothing shows it held. Until 2026-12-25 the first such poll stopped the Waking and called it `scratch_limit_exceeded`, which ended payloads that close a directory only for a moment, as this repository's own tests do. The price is that growth inside a closed directory goes unseen for up to five polls. The status is additive keyword vocabulary decoded like the other two, and `scratch_poll_ms` is optional on the body: every body written before it states `enforced` or `not_established` and no interval, which is exactly what it means, so no layout version moved.

**[Implemented 2026-09-05]** STDIO capture is the first ceiling to exercise that refusal in code. The transport a capture is enforced through — the engine-created endpoint, its read end, and the ephemeral file a stdin value is materialized into — is established **before** the payload is launched. If any of it cannot be established, the Waking never spawns anything and terminalizes with the registered detail code `capture_unenforceable`, which asserts exactly that no payload process ran. It is deliberately not `spawn_failed`, which asserts a spawn was attempted, for the same reason `secret_unresolved` is not: preserving "the payload never launched" is the whole point of the code.

---

## 10. Persistence and explanation

`EffectiveResourceCeilings` is the resource-ceiling sub-component of the Waking's effective execution envelope and retained execution provenance.

History must be able to answer what ceilings were explicitly authored; what defaults came from pinned execution resource policy; what effective finite resource ceilings the Waking actually ran under; which executor/backend enforced it; whether a terminal resource-limit fact was established; and what usage observations, if any, were retained.

**[Implemented 2026-09-05, corrected 2026-09-06]** The Waking's `EnvelopeSummary` carries exactly five members: `ceilings`, `network`, `scope`, `stderr` and `stdout`. The two stream members state whether that stream was **captured** — claimed by a semantic slot — or **uncaptured**, and nothing else. The effective byte ceiling a captured stream was enforced under is *not* stated beside its mode, though it was between 2026-09-05 and this correction: it is one dimension of `EffectiveResourceCeilings`, which the `ceilings` member holds whole, together with the wall clock, the core-file ceiling, the scratch footprint and the private `/dev/shm` with their enforcement statuses. One value, one encoder, so two conforming encoders of one contract cannot disagree and the reuse key cannot describe a program the record does not. Which retention policy governed an unclaimed stream is not in the envelope at all: the envelope is the process-visible execution contract, and a retention policy is not something the process could observe. The retention disposition, the completeness of each capture, and the content identities of whatever was kept live on the Waking's result beside the evidence they describe, where a reader looking for evidence will already be.

The exact record fields may evolve with the implementation plan, but later `why`/analysis must not need to read a current build's private default constants to explain a historical Waking.

This follows the same law already implemented for wall-clock timeout: effective execution policy is recorded as history, not reconstructed from whatever defaults a later binary happens to ship.

---

## 11. V1 conformance obligations

The first complete `EffectiveResourceCeilings` implementation must prove at minimum — and **[2026-09-06]** every item below is discharged except where the item itself says otherwise, by the fixtures `architecture-test-contract-assessment.md` §5.16 lists:

1. every Waking has a finite effective wall-clock ceiling;
2. every additional resource dimension admitted to the active V1 resource-ceiling set resolves to a finite effective ceiling before launch;
3. omitted Summon authoring resolves from pinned execution policy rather than ambient executor defaults — **[Re-sequenced 2026-09-06]** discharged by `agent-plans/2026-09-06-pinned-execution-resource-policy.md`, which is sequenced behind the instance-level record and resume work it depends on, not by the ceilings plan; until it lands, the interim answer of §4 (build constant, effective value recorded on every envelope) is the stated one;
4. an explicit authored ceiling survives normalization/elaboration into the effective Waking envelope;
5. retries preserve the exact `EffectiveResourceCeilings`;
6. changed resource ceilings are not silently treated as the same execution contract for exact substitution;
7. an executor unable to enforce a required ceiling refuses before payload launch;
8. resource-limit outcomes are typed only where the backend can establish them;
9. sandboxed and explicitly weak/unsandboxed paths are truthful about enforcement;
10. `why` can explain authored/default/effective values from retained facts;
11. no execution-machine concurrency/admission semantics are introduced by this work, and no per-Waking field acquires machine-capacity meaning;
12. ~~enabled STDIO capture has finite effective byte ceilings, with semantic overflow failing rather than truncating into a semantic value;~~ **[Discharged 2026-09-05.]** Every capture has a finite effective ceiling; the ceiling is enforced by a bounded reader rather than measured afterwards; a semantic overflow terminalizes `execution_failed/stdio_capture_limit_exceeded` and produces no value; a transport that cannot be established refuses before launch with `capture_unenforceable`; and each effective ceiling is recorded on the Waking's envelope so no later binary's constants are needed to explain it;
13. writable filesystem growth is bounded at whole-Waking scope rather than being misrepresented by a per-file `RLIMIT_FSIZE` alone — **[Narrowed 2026-09-06, and partly discharged the same day]** the ceilings plan bounded the engine-provided scratch surface only, and it is built and measured end to end on a host that grants namespaces: under `size=1MiB,nr_inodes=32` a payload held exactly the byte bound and stopped at the entry bound, both `ENOSPC` and neither a signal. **[Revised 2026-12-03]** The surface is now a disk directory under the engine's watchdog, measured end to end above (§8): a fast writer is stopped with `scratch_limit_exceeded` within one poll of the bound, and the record says `monitored` because that poll is a window. **This item stays open** for the two surfaces that mechanism does not reach: host-backed writable scopes, which are bind mounts onto real filesystems and take no mount option, and engine-owned capture spill, bounded per Waking by the two stream ceilings summed but by author choice alone until an operator maximum exists. Both are tracked in `DEFERRED.md`;
14. no API/model/provider-specific economic vocabulary enters `EffectiveResourceCeilings`.

The implementation sequence is tracked in [`../agent-plans/2026-09-03-waking-resource-ceiling-plan.md`](../agent-plans/2026-09-03-waking-resource-ceiling-plan.md).
