# Runtime provider milestone sequencing

**Status:** architecture scheduling refinement  
**Refines:** `docs/runtime-environment-and-secret-semantics.md`  
**Scope:** implementation sequencing only; does not change the Runtime semantic model

The Runtime architecture remains provider-neutral: Rituals select named Runtime definitions; GIWRI authorizes and retains provider activity through `RuntimeResolution` / `RuntimeResolutionResult`; providers make executable userspace available on executors; every Waking records the successful RuntimeResolutionResult whose realization it actually used; GIWRI owns execution-view, secret, capability, sandbox, lifecycle, evidence, and provenance semantics.

There is no graph-instance-wide RuntimeBinding record. A GraphInstance pins the Runtime definition. Runtime realization is physical Waking provenance and may vary between Wakings when the authored Runtime definition permits that variation.

This document refines implementation scheduling after separating Runtime semantics from hermetic provider integration.

## Milestone 2.1 — Runtime semantics and secrets

M2.1 implements the semantic/control layer:

- named Runtime definitions, carrying the capability vocabulary that the retired per-Summon `runtime` block used to carry, under a Ritual-domain schema bump;
- Ritual default and per-Summon selection, with `timeout` remaining a Summon-level key and no per-Summon capability narrowing/extension;
- exact Runtime-definition identity;
- authoritative retained `RuntimeResolution` / `RuntimeResolutionResult` around provider activity, with provider work forbidden before resolution authority and Waking forbidden before a successful result;
- provider-neutral `RuntimeRealization` boundary;
- Waking→RuntimeResolutionResult provenance naming the realization actually used;
- opportunistic reuse of locally available successful results;
- fresh resolution after cache loss/executor change, with variation allowed where the pinned Runtime definition itself permits a mutable source;
- explicit non-secret environment composition;
- secret requirements and engine-private resolution;
- environment/file secret delivery;
- known non-launch generalized above `SandboxError`, with ordinary retry policy governing known Waking results and `ambiguous_retry` reserved for missing Waking results;
- inspection/provenance;
- explicitly unsandboxed host execution as a weak bootstrap realization through the same RuntimeResolution and Waking machinery.

M2.1 does not require a complete sandboxable userspace provider. It must not claim hermeticity, filesystem/process least authority, or cross-Waking userspace equivalence for its bootstrap realization.

## Milestone 2.2 — OCI hermetic Runtime provider — **landed**

M2.2 adds the first strongly identified sandboxable userspace provider using established OCI tooling inside the M2.1 RuntimeResolution authority/result lifecycle. It is complete; what follows describes the delivered milestone, and `docs/roadmap.md` lists the landed scope item by item.

OCI is first because an unpacked/snapshotted OCI root filesystem fits the current Linux namespace + `pivot_root` sandbox with the least new representation machinery.

This is not adoption of container execution semantics. OCI provides userspace packaging/resolution; GIWRI remains authoritative for command execution, inputs/outputs, writable workflow state, environment composition, secrets, network authority, resources, RuntimeResolution history, Waking lifecycle, and provenance.

M2.2 had to settle provider-specific recovery for interrupted OCI RuntimeResolution, and it did, by measurement rather than by the tooling's promise. The adapter is limited to replay-defensible reference resolution, read-only acquisition, content-addressed caching in a cache GIWRI owns, and local materialization — never image publication or workflow-authored mutation. Every write on that path is either content-addressed and verified or a local tree destroyed and rebuilt, so an interrupted resolution is retried by re-running the identical operation: it never consults Summon `ambiguous_retry`, and it never requires explicit provider reconciliation. Replay safety is not digest stability; a retried resolution of a mutable tag may truthfully return a different manifest, which is the same retained variation the next paragraph describes arriving through the retry path.

Every OCI-backed Waking records the exact immutable image realization it used. If the Runtime source is an immutable digest, later resolution must reproduce that identity or fail. If the Runtime source is deliberately mutable, later Wakings may truthfully record different digests after re-resolution. That environmental variation is retained rather than collapsed.

Two immutability claims meet here and are not the same claim. An authored digest may name an **index** rather than a platform manifest, so honouring the authored reference does not mean the realization identity equals the digest the author wrote. The realization identity is the **platform manifest** digest, always: two Wakings that resolved one index on different architectures did not obtain the same userspace, and an equivalence claim over index digests would silently say they did. Platform selection is therefore load-bearing on the identity, the selected platform is recorded on every result, and the resolved index digest is retained as provenance when the reference went through one.

M2.2 is the first milestone that demonstrates full sandboxed least-authority separation and supplies strong realization identity suitable for later exact-reuse reasoning. Both are measured rather than asserted: the least-authority specimen runs under real isolation against a real OCI realization, and network conformance measures both halves of the coarse V1 network model with the payload's trust store and name databases coming from projected userspace alone. The kernel-level halves of both specimens skip with a printed reason on a host that refuses unprivileged user namespaces and run on CI, exactly as the sandbox's own kernel criteria do.

## Milestone 2.3 — Nix Runtime provider and provider-neutrality proof — next

M2.3 adds Nix using ordinary Nix tooling to realize an immutable closure/environment through the same RuntimeResolution authority/result lifecycle.

Nix is deliberately second because its natural physical shape differs from OCI: read-only `/nix/store` closure paths plus a provider-produced executable environment rather than one conventional root filesystem.

Supporting both through the same RuntimeRealization→Waking contract is the conformance test that the abstraction is genuinely provider-neutral rather than “container image” under a generic name.

GIWRI must not reimplement Nix evaluation, closure computation, package management, or store semantics. Nix-shaped runtimes may remain Nix-shaped.

M2.3 separately establishes whether the selected Nix realization mode is replay-safe after an ambiguous RuntimeResolution. Initial support should prefer locked/sandboxed/pure paths whose replay behavior can be characterized and refuse uncharacterized impure modes.

As with OCI, each Waking records the exact successful RuntimeResolutionResult it actually used. Locked inputs constrain later resolution through Nix's own identity model; GIWRI does not add a separate graph-wide realization lock.

## Relationship to Milestone 3

M3 exact reuse must account for the actual Runtime realization of the historical Waking and the proposed new execution.

M2.1 established the identity, authority, and provenance seam. M2.2 supplied the first strong hermetic realization identity. M2.3 stress-tests that the realization model is not tied to OCI/rootfs representation.

Historical reuse reasoning follows:

```text
historical Waking
    -> RuntimeResolutionResult
    -> exact/coarse realization identity and provenance
```

M3 never re-resolves a mutable provider source merely to reinterpret what environment an old Waking used.

A conservative future reuse rule is approximately:

```text
same semantic inputs
+ same relevant Summon definition
+ compatible historical/current Runtime realizations
+ compatible execution policy
-> candidate for exact reuse
```

Different exact realizations are not exact-runtime-compatible by default. A future explicit compatibility policy may prove broader equivalence. Unsandboxed/weak host execution remains `reuse=never` unless a deliberately weaker policy is designed.

M3 planning may now proceed, because M2.2 has supplied a strong realization identity — but generic reuse code must not hard-code OCI/rootfs assumptions that make M2.3 second-class, and M2.3 is the milestone that will catch it if it does.

## Framing

The split preserves the broader architecture:

> **GIWRI treats the runtime the way a build system treats its toolchain, and treats the agent computation graph the way a build system treats its dependency graph—but retains the failures, alternatives, interventions, and histories that ordinary build systems are designed to forget.**

> **GIWRI wants the artifact and the remains of how you got there, because those remains are the empirical substrate.**

Provider construction attempts are retained empirical history, and each Waking records which resulting userspace it actually received. GIWRI's content identity, provenance, evidence, and future reuse policy remain the higher-level layer.