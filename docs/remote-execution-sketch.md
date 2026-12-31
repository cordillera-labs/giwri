# Remote execution sketch

**Status:** exploratory sketch, 2026-10-04. Not normative, not scheduled, not on the V1 critical path.  
**Scope:** what a remote Waking executor could look like when the remote substrate is a hosted, highly scalable platform (Cloudflare Workers, Containers, R2 and Durable Objects as the motivating example), and which existing GIWRI laws such an executor must preserve  
**Non-goals:** choosing a vendor; a scheduler or machine-admission design; remote boundary Summons; a hosted service; git interoperability; any schema change

This sketch elaborates the migration path already recorded in
[`FUTURE_SCALING_CONCERNS.md`](../FUTURE_SCALING_CONCERNS.md) ("Execution
Topology: Local CLI Executor → Multi-Executor / Remote Worker Pool"). None of
that section's trigger conditions has appeared. Where this sketch and an
authoritative document disagree, the authoritative document wins.

## Motivation

Wide fan-out is the workload a hosted executor pool would serve: the
"20,000 short replicas with only four executors" row of
[`workflow-tooling-failure-matrix.md`](research/workflow-tooling-failure-matrix.md), and
the many-replicate runs per graph variant that the EAGE research program needs
as evidence. A platform that starts thousands of isolated instances on demand
would raise useful local concurrency without GIWRI operating a cluster.

## The substrate is not the history

The tempting shape is to put GIWRI's history into the platform's versioned
store. In the motivating example that store is Cloudflare Artifacts, which
"speaks git". GIWRI should not do this:

- a git tree hash is not a GIWRI `ContentDigest`, and git file modes are not
  the OS-agnostic intent flags of
  [`portable-tree-and-effect-semantics.md`](portable-tree-and-effect-semantics.md);
- git's history graph is not the causal fact graph of
  [`causal-history-and-convergence-semantics.md`](causal-history-and-convergence-semantics.md),
  and it does not preserve legitimate concurrent facts by identity-preserving
  union;
- binding authority to a foreign versioned interface would make GIWRI
  identities depend on that interface's identity scheme.

A git-speaking store can at most be a one-way **projection** for humans and git
clients, which nothing reads back as authority.

## Role split

A hosted platform plays up to three separable roles. Each one maps onto an
existing GIWRI seam.

| GIWRI role | Hosted primitive (Cloudflare example) | Existing seam |
| --- | --- | --- |
| Execution mechanism for one Waking | Containers / Sandbox SDK, which run arbitrary Linux processes | executor transport ([`FUTURE_SCALING_CONCERNS.md`](../FUTURE_SCALING_CONCERNS.md)) |
| Payload bytes | R2 object storage, keyed by content digest | a further `PhysicalObjectStore` adapter; hydration restores the same `ContentDigest` and creates no new observation |
| Dispatch and relay | Workers | none yet; a mechanism, never an authority |
| Single writer for one Waking's in-flight state | Durable Object keyed by `WakingId` | none yet; see below |
| Durable history | **stays with the coordinator** in the first step | record admission is unchanged |

Workers alone cannot be the executor. They are V8 isolates, and
[`execution-sandbox-isolation.md`](execution-sandbox-isolation.md) already
rejects language-level isolation because a Waking runs arbitrary binaries.

A per-Waking Durable Object needs no global lock. One Waking has one terminal
outcome, so the object is a single writer for that identity only, which stays
consistent with the decentralized-operation bias. It would hold in-flight
state; it would not admit records.

## Exchange shape

```text
coordinator ──WakingOffer──▶ remote executor
              { WakingId,
                execution-view tree digest,
                pinned Runtime / Summon execution contract,
                EffectiveResourceCeilings,
                effect authority }

remote executor ──▶ admission fact | refusal fact
remote executor ──▶ output payloads into the digest-keyed store
remote executor ──▶ attempt evidence, RuntimeResolutionResult, terminal observation

coordinator: admits the returned immutable facts by identity-compatible union,
             exactly as it would merge copied history
```

The coordinator keeps the authority boundary, so workers remain execution
mechanisms and no shared `RecordRegistry` is needed. Direct worker admission is
a later, separate step that the scaling document already pairs with a shared
registry.

## Laws a remote executor must preserve

1. **Refuse, never weaken.** An executor that cannot enforce a Waking's
   contract refuses before payload launch. This is the rule
   [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md)
   already applies to ceilings, extended to isolation.
2. **Durable Waking authority before launch**, as in
   [`control-execution-semantics.md`](control-execution-semantics.md).
3. **Per-Waking runtime provenance.** Each Waking records the Runtime
   realization it actually obtained. No graph-instance-wide runtime pin.
4. **Executor loss is an ambiguity source.** It already appears in
   [`effect-ambiguity-and-retry-semantics.md`](effect-ambiguity-and-retry-semantics.md),
   so the existing ambiguous-Waking replay policy covers it.
5. **Hard concurrency limits belong to the host.** On a hosted platform that
   means the platform's instance quotas. The coordinator schedules against
   advertised capacity and cannot override a host refusal.
6. **Payload movement is CAS hydration**, never ad-hoc file copying.
7. **Boundary Summons stay local.** Capture and Publish cross a project-local
   path; remote boundary Summons are deferred
   ([`boundary-summon-semantics.md`](boundary-summon-semantics.md)).

## A microVM sandbox backend

A single-tenant instance does not by itself replace the Waking sandbox. It can
take the sandbox's place only when both of these hold:

- **the engine stays outside the boundary**, holding every credential and
  record path, so that the payload can neither reach engine-private authority
  nor forge its own outputs or evidence;
- **the instance contains exactly the execution view**, with a root filesystem
  built from the view and pinned Runtime, not from a general-purpose image
  whose undeclared contents would make recorded provenance wrong.

A warm instance that runs Wakings one after another hosts several workers over
time and still needs the in-process sandbox, or a reset between Wakings.

The natural shape for an instance that meets both conditions is a **microVM
sandbox initializer**: a second backend behind the existing seam. It consumes
the same `SandboxSpec` that `giwri-sandbox-helper` consumes today and enforces
it with a VM boundary instead of namespaces, Landlock and seccomp. Waking
authority, provenance, ceilings and refusal stay unchanged. Only the recorded
enforcement profile differs.

The idea has local-first value too, later than the namespace sandbox: Wakings
on non-Linux hosts, a stronger boundary for untrusted agent payloads, and the
kernel recorded as part of Runtime provenance. The only present-day obligation
is cheap. The sandbox request should describe *what* to enforce (view,
ceilings, effect authority), not *how* Linux enforces it, so that a VM backend
needs no protocol redesign.

## Open questions

- **Isolation on a hosted container.** Does `giwri-sandbox-helper` run inside
  the platform's container, with user namespaces, Landlock and seccomp
  available? If not, the executor is a different isolation class. Each
  executor would then advertise an *enforcement profile*, recorded in
  provenance, and Wakings whose contract exceeds it are refused. A small spike
  would answer this before any design work.
- **Runtime delivery.** The OCI provider already produces root filesystems, so a
  container image is a natural carrier for a pinned Runtime. How does an image
  the platform pulls relate to the realization GIWRI records?
- **Effect authority off-host.** Network egress and secret delivery on a hosted
  executor need their own mapping onto
  [`effect-authority-semantics.md`](effect-authority-semantics.md) and
  [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md).
- **Host-local objects.** Item 7 of
  [`waking-host-filesystem-boundary.md`](waking-host-filesystem-boundary.md)
  asks how remote execution treats an object that exists only on one host.
- **Placement.** The transport, enforcement profile and object-store adapter
  are vendor-neutral and belong in this repository. A vendor-specific
  deployment could live in a separate adapter.
