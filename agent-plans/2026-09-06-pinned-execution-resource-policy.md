# Plan: pinned execution resource policy — layer 2 of the ceiling model

**Date:** 2026-09-06
**Status:** Not Started
**Scope:** Design and land the non-secret execution-configuration surface that supplies finite defaults for every engine-policy and authorable resource ceiling — the "execution resource policy" that `docs/waking-resource-ceiling-semantics.md` §4 names as layer 2 — so that an omitted authored ceiling resolves from a value pinned at GraphInstance admission and reconstructed byte-identically on resume by another executor, rather than from whichever build constant the executing binary happens to ship. Absorb the build constants that currently stand in for that layer (`DEFAULT_CEILING`, `DEFAULT_CAPTURE_LIMIT`, and the writable-footprint default the ceilings plan adds beside them), define the host/operator hard-maximum refusal, and give `why` the authored/policy-default/effective distinction. Split out of `agent-plans/2026-09-03-waking-resource-ceiling-plan.md` R2 on 2026-09-06 (sixth review, owner direction): after R0 that slice pinned one new value yet carried a whole persistence-and-configuration design, and the bounded-work content of the ceilings plan should not wait on it.
**Consumes:** `docs/waking-resource-ceiling-semantics.md` §4, §10, §11; `docs/execution-identity-and-environment.md` (run identity and environment cohorts, which admission-time pinning must not disturb); `docs/causal-history-and-convergence-semantics.md` (a pinned policy is a recorded fact, not mutable current state); `docs/decentralized-project-state.md`; the ceilings plan's landed R1 (`EffectiveResourceCeilings`, one resolver seam) and R4 (envelope placement, `WAKING_RECORD_SCHEMA` 5) — this plan does not start before those exist; `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` for the one surface it rules out.
**Unblocks:** semantics §4 layer 2 as stated rather than as a build constant; §11 conformance item 3; operator-configurable defaults without a rebuild; the host hard-maximum refusal as a recorded, explainable fact.
**Does not implement:** any new resource dimension or authored key; enforcement mechanisms (the ceilings plan's R5); per-Waking ceilings on Runtime definitions (semantics §3 forbids it); execution-machine admission, capacity, or scheduling semantics (§7 and the ceilings plan's R8); secrets or secret-bearing configuration; a change to what an authored `timeout` or slot `limit` means.

## 1. Why this is its own plan

The ceilings plan's R0 closed the V1 vocabulary to wall clock, two stream ceilings, core-file zero, and the writable footprint. Of those, only the footprint needs a new default, and the two existing defaults are build constants that semantics §4 already declares "an acceptable interim answer rather than a silent one", because every effective value is recorded on the Waking's envelope (layer 3). What §4 leaves open — that a *pinned policy* rather than a build supplies the default — is a persistence and configuration design: where the policy lives, how it is normalized and pinned at admission, how resume on a second executor reconstructs it, how an operator maximum refuses without clamping, and how `why` explains three layers instead of two. None of that is bounded-work content, and all of it rides on record-shape decisions that deserve their own review line.

Two rules hold throughout:

> **The pinned policy is a recorded fact of the GraphInstance, not machine-local configuration.** It is read into history at admission and reconstructed from history afterwards. This is the opposite of the machine-local engine configuration the Capture allowlist plan introduces, which is defined as never influencing captured identity or entering recorded history — that surface is disqualified as the home for resource policy for exactly that reason.

> **A policy default is a default, not a contract change.** Default origin never alters numeric enforcement semantics; an authored value and a policy-defaulted value that resolve to the same number produce the same `EffectiveResourceCeilings` and the same reuse key. What differs is provenance, and provenance lives beside the value for `why`, not inside it.

## 2. Verified starting facts

- `crates/giwri-exec/src/activation.rs` holds `DEFAULT_CEILING` (one hour) and `DEFAULT_CAPTURE_LIMIT` (64 MiB); `ActivationPlan::effective_ceiling` and `ActivationPlan::capture_mode` resolve authored-or-default. The ceilings plan's R1 moves both behind one resolver seam; this plan replaces the seam's constant source with the pinned policy and is not startable before that seam exists.
- No pinned effective execution-configuration surface exists in the repository today (surveyed 2026-09-06: no such type or record family in `docs/` or `crates/`). Semantics §4 says "the exact location and syntax of the execution resource policy remain an implementation-surface decision".
- Every effective ceiling is already recorded on the Waking's envelope and digested wholesale into the reuse key (`crates/giwri-exec/src/reuse_key.rs`), so the defaults' *origin* is not in the key and must not become so.
- The ceilings plan's R5 defines the sandboxed backend's pre-launch refusal for a footprint it cannot mount; the host/operator *hard maximum* — a refusal because the resolved ceiling exceeds what the operator permits, not because the mechanism is absent — has no home until this plan.
- Provider acquisition runs under its own constants (`INVOCATION_CEILING`, `SAID_CEILING` in `crates/giwri-exec/src/hermetic_store_tooling.rs`), outside the Waking envelope; they are not layer-2 debt and are not absorbed here.

## 3. Settled design choices

1. **One policy value, one record.** The policy is one normalized value with one canonical encoder, pinned once per GraphInstance at admission and referenced from the instance's admission facts. It is never re-read from the host after admission.
2. **Pinned at admission; reconstructed on resume.** Resume on any executor resolves omitted ceilings from the pinned value. An executor that cannot find the pinned value refuses; it never substitutes its own constants.
3. **The build constants become the policy's fallback source at admission only.** When no operator policy is present, admission pins the build's constants *as the policy* — recorded, so that later `why` reads the pinned record and never the binary. After this plan, the constants are consulted exactly once per GraphInstance, at admission, and nowhere else.
4. **Hard maximum refuses; it never clamps.** An operator maximum below a resolved ceiling refuses the Waking before launch with a typed, located refusal distinguishable from a payload failure and from a mechanism-absent refusal. The Waking's contract is never rewritten.
5. **Default origin is provenance, not contract.** `why` distinguishes authored / policy-default / effective; the reuse key and enforcement see only the effective value.
6. **Not on Runtimes; not machine-local.** Semantics §3 keeps ceilings off Runtime definitions; §1 of this plan keeps them off machine-local engine configuration.

## 4. Implementation checklist

### Step 1 — tests first

- [ ] A pinned policy round-trips through admission and resume on a second executor byte-identically (two executor instances, one GraphInstance, same resolved ceilings for an omitted `timeout`, an omitted slot `limit`, and the footprint).
- [ ] With no operator policy present, admission pins the build constants as the policy and a later `why` explains the default from the pinned record with the constants renamed in the test binary — proving nothing reads them after admission.
- [ ] A host maximum below a resolved ceiling refuses before launch; the refusal is typed and located, distinguishable from `capture_unenforceable` and from the footprint mechanism-absent refusal; no payload process ran; the Waking's recorded contract is unchanged.
- [ ] Authored value and policy-defaulted value resolving to the same number produce identical `EffectiveResourceCeilings` encodings and identical reuse keys; `why` output differs.
- [ ] The policy value's encoder has a closed member set (the same discipline the ceilings plan applies to `EnvelopeSummary`), so a new default cannot join unnoticed.
- [ ] An executor resuming a GraphInstance whose pinned policy it cannot resolve refuses rather than defaulting.

### Step 2 — surface and record

- [ ] Choose the narrowest existing non-secret execution-configuration surface that can carry per-GraphInstance resource defaults, after inspecting the current admission facts and their record family; do not invent a new file if an existing admission-time record can carry one more member. Record the choice and the rejected alternatives here before implementing.
- [ ] Define the policy value: wall-clock default, per-stream capture default, footprint default (bytes and entries). Preserve the current constant values unless evidence motivates a change.
- [ ] Pin the normalized policy at GraphInstance admission; reference it from the instance's admission facts; advance the affected record schema constant in the same change, refusing rather than migrating pre-bump bodies (this precedes schema freeze).
- [ ] Replace the constant source behind the ceilings plan's resolver seam with the pinned policy; delete the constants' remaining production reads outside admission, with a rules-check or test that pins their absence.

### Step 3 — hard maximum and `why`

- [ ] Add the operator hard-maximum surface (machine-local is acceptable *here*: a maximum is a property of the host that refuses, not of the instance's contract) and the typed pre-launch refusal.
- [ ] Extend `why waking` and machine JSON with authored / policy-default / effective per dimension, read from retained facts only.

### Step 4 — documents

- [ ] Rewrite semantics §4's `[Stated 2026-09-05]` paragraph: layer 2 is now the pinned policy; the constants are its admission-time fallback source; qualify the "whole of the debt" sentence for the provider-acquisition constants, which remain outside the Waking envelope.
- [ ] Discharge semantics §11 item 3 and remove its `[Re-sequenced 2026-09-06]` annotation.
- [ ] Update `docs/execution-identity-and-environment.md` if admission-time pinning touches any cohort or identity statement there; otherwise record that it does not.

### Step 5 — validation

- [ ] Run `scripts/check.sh`: architecture checks, formatting, pedantic Clippy with warnings denied, the full workspace test suite, and the coverage gate (`scripts/coverage.sh`: 100% functions and lines, the documented region threshold). Fix every failure. `cargo clean` afterwards if working in a disposable worktree.

## 5. Non-goals

- No new dimension, no authored key, no change to the closed V1 vocabulary.
- No enforcement mechanism: this plan supplies numbers; the ceilings plan's R5 applies them.
- No scheduler, capacity, reservation, or admission-limit semantics; a hard maximum is a refusal, not a capacity model.
- No defaults on Runtime definitions and no defaults in machine-local engine configuration that never enters history.
- No absorption of the provider-acquisition constants.

## 6. Completion boundary

Complete when: an omitted authored ceiling resolves from a value pinned at admission and reconstructed byte-identically on another executor; the build constants are read only as the admission-time fallback and a test proves nothing consults them afterwards; an operator maximum refuses without clamping and the refusal is typed, located, and distinguishable; `why` explains all three layers from retained facts; semantics §4 and §11 item 3 state the landed behaviour; and the full gate passes.
