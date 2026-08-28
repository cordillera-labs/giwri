# Runtime provider milestone sequencing

**Status:** architecture scheduling refinement  
**Refines:** `docs/runtime-environment-and-secret-semantics.md`  
**Scope:** implementation sequencing only; does not change the Runtime semantic model

The Runtime architecture remains provider-neutral: Rituals select named Runtime definitions; providers realize executable userspace; GIWRI owns execution-view, secret, capability, sandbox, lifecycle, evidence, and provenance semantics.

This document refines the implementation schedule after separating Runtime semantics from hermetic provider integration.

## Milestone 2.1 — Runtime semantics and secrets

M2.1 implements the semantic/control layer:

- named Runtime definitions, carrying the capability vocabulary that the retired per-Summon `runtime` block used to carry, under a ritual-domain schema bump;
- Ritual default and per-Summon selection, with `timeout` remaining an authored Summon-level key and no per-Summon capability narrowing or extension;
- exact Runtime-definition identity;
- provider-neutral `RuntimeRealization` boundary;
- explicit non-secret environment composition;
- secret requirements and engine-private resolution;
- environment/file secret delivery;
- truthful pre-launch failure semantics;
- inspection/provenance;
- explicitly unsandboxed host execution as a weak bootstrap realization through the same Runtime machinery.

M2.1 does not require a complete sandboxable userspace provider. It must not claim hermeticity or filesystem/process least authority for its bootstrap realization.

## Milestone 2.2 — OCI hermetic Runtime provider

M2.2 adds the first strongly identified sandboxable userspace provider using established OCI tooling.

OCI is first because an unpacked/snapshotted OCI root filesystem fits the current Linux namespace + `pivot_root` sandbox with the least new representation machinery.

This is not adoption of container execution semantics. OCI provides userspace packaging/resolution; GIWRI remains authoritative for command execution, inputs/outputs, writable workflow state, environment composition, secrets, network authority, resources, Waking lifecycle, and provenance.

M2.2 is the first milestone that must demonstrate full sandboxed least-authority separation among named Runtimes and provide a strong Runtime realization identity suitable for later exact-reuse reasoning.

## Milestone 2.3 — Nix Runtime provider and provider-neutrality proof

M2.3 adds Nix using ordinary Nix tooling to realize an immutable closure/environment.

Nix is deliberately second because its natural physical shape differs from OCI: read-only `/nix/store` closure paths plus a provider-produced executable environment rather than one conventional root filesystem.

Supporting both through the same executor-facing `RuntimeRealization` contract is the conformance test that the abstraction is genuinely provider-neutral rather than “container image” under a generic name.

GIWRI must not reimplement Nix evaluation, closure computation, package management, or store semantics. Nix-shaped runtimes may remain Nix-shaped.

## Relationship to Milestone 3

M3 exact reuse must account for effective Runtime realization.

M2.1 establishes the identity and provenance seam. M2.2 supplies the first strong hermetic realization against which exact-reuse policy can be exercised. M2.3 stress-tests that the realization model is not tied to OCI/rootfs representation.

M3 planning may proceed once M2.2 has produced a strong realization identity, but generic reuse code must not hard-code assumptions that make the M2.3 Nix provider second-class or require a conventional rootfs.

Conservative default across providers:

> **Different provider realizations are different execution environments unless an explicit future compatibility policy proves otherwise.**

## Framing

The split preserves the broader architecture:

> **GIWRI treats the runtime the way a build system treats its toolchain, and treats the agent computation graph the way a build system treats its dependency graph—but retains the failures, alternatives, interventions, and histories that ordinary build systems are designed to forget.**

> **GIWRI wants the artifact and the remains of how you got there, because those remains are the empirical substrate.**

The provider milestones concern the literal construction of executable userspace. GIWRI's own build-system-like content identity, provenance, evidence, and future reuse policy remain a separate higher-level layer.
