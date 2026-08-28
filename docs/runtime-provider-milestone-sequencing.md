# Runtime provider milestone sequencing

**Status:** architecture scheduling refinement  
**Refines:** `docs/runtime-environment-and-secret-semantics.md`  
**Scope:** implementation sequencing only; does not change the Runtime semantic model

The Runtime architecture remains provider-neutral: Rituals select named Runtime definitions; GIWRI authorizes and retains provider activity through `RuntimeResolution` / `RuntimeResolutionResult`; strong providers establish one graph-instance `RuntimeBinding` to an exact realization identity; providers make compatible userspace available on executors; GIWRI owns execution-view, secret, capability, sandbox, lifecycle, evidence, and provenance semantics.

This document refines the implementation schedule after separating Runtime semantics from hermetic provider integration.

## Milestone 2.1 — Runtime semantics and secrets

M2.1 implements the semantic/control layer:

- named Runtime definitions, carrying the capability vocabulary that the retired per-Summon `runtime` block used to carry, under a ritual-domain schema bump;
- Ritual default and per-Summon selection, with `timeout` remaining an authored Summon-level key and no per-Summon capability narrowing or extension;
- exact Runtime-definition identity;
- authoritative retained `RuntimeResolution` / `RuntimeResolutionResult` records around provider activity, with provider work forbidden before resolution authority;
- authoritative `RuntimeBinding` for strong realizations: one atomic graph-instance selection per `(GraphInstance, RuntimeDefinition)` mapping to one exact realization identity;
- explicit separation between the graph's strong RuntimeBinding and executor-local acquisition observations, so cache loss or executor migration may produce a new RuntimeResolutionResult without changing the graph's semantic runtime identity;
- provider-neutral `RuntimeRealization` boundary;
- explicit non-secret environment composition;
- secret requirements and engine-private resolution;
- environment/file secret delivery;
- known-non-launch generalized above `SandboxError`, with ordinary retry policy governing known Waking results and `ambiguous_retry` reserved for missing Waking results;
- inspection/provenance;
- explicitly unsandboxed host execution as a weak bootstrap realization through the same RuntimeResolution and Waking machinery, with no fabricated RuntimeBinding and a fresh weak resolution observation per Waking.

M2.1 does not require a complete sandboxable userspace provider. It must not claim hermeticity, cross-Waking userspace equivalence, or filesystem/process least authority for its bootstrap realization.

## Milestone 2.2 — OCI hermetic Runtime provider

M2.2 adds the first strongly identified sandboxable userspace provider using established OCI tooling **inside the M2.1 RuntimeResolution / RuntimeBinding lifecycle**.

OCI is first because an unpacked/snapshotted OCI root filesystem fits the current Linux namespace + `pivot_root` sandbox with the least new representation machinery.

This is not adoption of container execution semantics. OCI provides userspace packaging/resolution; GIWRI remains authoritative for RuntimeResolution history, RuntimeBinding selection, command execution, inputs/outputs, writable workflow state, environment composition, secrets, network authority, resources, Waking lifecycle, and provenance.

M2.2 must settle the provider-specific recovery law for an interrupted OCI RuntimeResolution rather than inheriting Summon `ambiguous_retry`. The initial OCI adapter should be limited to provider operations whose repetition is safe under the selected tooling contract: immutable/mutable-reference resolution, read-only acquisition, provider-native cache population, and local materialization — never image publication or other workflow-authored mutation.

The first successful strong result atomically establishes one graph-instance RuntimeBinding. Concurrent first results that disagree remain evidence but only the bound identity may support Wakings. Later cache loss or executor migration reacquires that exact bound identity through a new RuntimeResolutionResult rather than re-following a mutable tag.

M2.2 is the first milestone that must demonstrate full sandboxed least-authority separation among named Runtimes and provide a strong RuntimeBinding suitable for later exact-reuse reasoning.

## Milestone 2.3 — Nix Runtime provider and provider-neutrality proof

M2.3 adds Nix using ordinary Nix tooling to realize an immutable closure/environment **through the same RuntimeResolution / RuntimeBinding lifecycle**.

Nix is deliberately second because its natural physical shape differs from OCI: read-only `/nix/store` closure paths plus a provider-produced executable environment rather than one conventional root filesystem.

Supporting both through the same executor-facing `RuntimeRealization` contract and the same graph-instance RuntimeBinding rule is the conformance test that the abstraction is genuinely provider-neutral rather than “container image” under a generic name.

GIWRI must not reimplement Nix evaluation, closure computation, package management, or store semantics. Nix-shaped runtimes may remain Nix-shaped.

M2.3 must separately establish whether the selected Nix realization mode is replay-safe after an ambiguous RuntimeResolution. That is a provider-infrastructure recovery question, not a Summon retry question; the initial conformance target should prefer ordinary sandboxed/pure Nix realization where repeated evaluation/substitution/build is provider-safe or otherwise require explicit reconciliation.

Nix physical/store reacquisition may produce a new RuntimeResolutionResult while retaining the same RuntimeBinding, just as OCI rootfs reacquisition does.

## Relationship to Milestone 3

M3 exact reuse must account for effective Runtime realization.

M2.1 establishes the identity, authority, binding, and provenance seam. M2.2 supplies the first strong hermetic RuntimeBinding against which exact-reuse policy can be exercised. M2.3 stress-tests that the realization model is not tied to OCI/rootfs representation.

M3 planning may proceed once M2.2 has produced a strong RuntimeBinding, but generic reuse code must not hard-code assumptions that make the M2.3 Nix provider second-class or require a conventional rootfs.

For strong providers, historical comparison follows `Waking -> RuntimeBinding -> exact realization identity`. `Waking -> RuntimeResolutionResult` remains acquisition provenance and may differ between Wakings that use the same bound runtime after cache loss or executor migration. Historical reuse never re-resolves a mutable provider source merely to decide what runtime old execution used.

Weak/unsandboxed runtimes have no strong RuntimeBinding and remain ineligible for authoritative exact reuse unless a deliberately weaker policy is designed later.

Conservative default across providers:

> **Different provider realizations are different execution environments unless an explicit future compatibility policy proves otherwise.**

## Framing

The split preserves the broader architecture:

> **GIWRI treats the runtime the way a build system treats its toolchain, and treats the agent computation graph the way a build system treats its dependency graph—but retains the failures, alternatives, interventions, and histories that ordinary build systems are designed to forget.**

> **GIWRI wants the artifact and the remains of how you got there, because those remains are the empirical substrate.**

The provider milestones concern the literal construction of executable userspace, but those construction attempts are no longer hidden setup: RuntimeResolution retains their authority and outcomes as empirical evidence, while RuntimeBinding retains the graph's strong realization choice separately from physical acquisition history. GIWRI's own build-system-like content identity, provenance, evidence, and future reuse policy remain a separate higher-level layer.
