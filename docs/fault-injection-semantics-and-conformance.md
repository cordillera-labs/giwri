# Fault injection semantics and conformance requirements

**Status:** normative architecture companion for the technical specification  
**Scope:** V1 fault campaigns, exact reuse, retries, revenance, deterministic pseudorandom fault assignment, and required conformance fixtures.

This document freezes the semantic requirements that the V1 fault engine must satisfy. It intentionally does not freeze Ritual surface syntax, the concrete fault-family catalog, the PRNG implementation, or the physical persistence layout.

The central boundary is:

> **V1 fault injection targets physical Wakings.**

Fault campaigns are execution overlays. They do not rewrite the functional Ritual definition, and they do not create hypothetical failures for work GIWRI correctly avoided executing through exact reuse.

---

## 1. Retry, revenance, and reuse

GIWRI distinguishes a semantic activation from its physical execution attempts.

- A **Summon** is a declared executable operation.
- An **Activation** is one semantic visit to that Summon.
- A **Waking** is one physical execution attempt for an Activation.
- A **retry** is another Waking of the **same unresolved Activation** after a retry-eligible Waking outcome.
- A **revenance** is a **new Activation** created because control flow later returns to the Summon.

The user-facing operational distinction is:

> **Retries execute again. Revenances revisit.**

A retry exists specifically because the Activation remains unresolved and another physical attempt is required. A retry therefore cannot be satisfied through exact substitution.

A revenance creates a new Activation. The new Activation undergoes ordinary reuse planning. If its effective execution semantics and reuse policy permit exact substitution, it may resolve from a compatible recorded success without a new Waking.

Therefore:

> **A retry is always a new Waking. A revenance may or may not create a Waking.**

Example:

```text
Summon A
  Activation A.0
    Waking retry=0 -> retryable failure
    Waking retry=1 -> success

... bounded control recurrence returns to A ...

Summon A
  Activation A.1             # revenance
    exact substitution       # no Waking
```

This distinction is normative and must remain visible in user-facing explanation, provenance, and `--why` output.

---

## 2. Reuse planning precedes Waking-scoped fault assignment

For V1, ordinary execution planning proceeds in this order:

```text
Activation becomes eligible
        |
        v
exact-reuse/substitution planning
        |
        +---- compatible substitution ----> resolve Activation
        |                                   no Waking
        |                                   no Waking fault decision
        |
        +---- physical execution needed --> create Waking
                                            derive fault decision
                                            execute Waking
```

A Waking-scoped fault decision exists only if the Waking itself exists.

Therefore:

> **Exact substitution is resolved before Waking-scoped fault randomness is evaluated.**

and:

> **A Waking-scoped fault decision must not determine whether its target Waking exists.**

The engine must not first calculate that a hypothetical Waking would fail and then use that result to bypass otherwise-valid exact reuse. That would make the intervention assignment alter the population of physical executions in a circular way and would destroy the meaning of exact substitution.

If a future campaign intentionally needs to force physical execution despite an otherwise-valid reusable result, bypassing substitution must be an explicit execution-overlay policy with its own provenance. It must not happen implicitly because a fault draw would have been positive.

V1 does not require such a reuse-bypass fault feature merely to implement ordinary Waking fault injection.

**[Stated 2026-09-05] Reuse planning is fault-blind on both sides.** The current side is required to be: planning never asks whether this Activation is fault-targeted, which is exactly the circularity above. The source side is fault-blind too, and today vacuously — nothing in this tree records an intervention on a Waking, so "no fault is active on the source" has no history that could make it false. The eligibility rule is nevertheless written as a total function over a fault-presence seam with one inhabitant, so that when interventions become recordable every decision site is a compile error rather than a place somebody has to remember to look. No `source_faulted` miss reason is minted until then: a reason no history can hold would be a spelling frozen before anything could mean it.

A substituted Activation evaluates no Waking-scoped fault decision at all, because there is no Waking. That is the ordering above, unchanged.

---

## 3. V1 fault scope

V1 fault campaigns target **Wakings only**.

This is deliberately narrower than a generic facility for faulting arbitrary engine state.

Typical V1 injected conditions may include fixture-safe forms of:

- process failure;
- timeout or termination;
- resource unavailability/pressure as exposed to the Waking;
- network unavailability or failure as exposed to the Waking;
- controlled output/result corruption or omission where implemented at the Waking boundary;
- other deterministic sandbox-visible perturbations.

The V1 campaign model does **not** attempt to model failures of GIWRI's own correctness machinery such as:

- erroneous cache lookup;
- incorrect reuse eligibility;
- planner bugs;
- CAS/provenance corruption;
- scheduler loss of work;
- transaction protocol bugs;
- engine-private metadata corruption.

Those belong in GIWRI's own unit, property, fuzz, crash-injection, and integration testing rather than ordinary Ritual fault campaigns.

---

## 4. Effective Waking execution envelope

A deterministic Waking fault decision must be addressed by the complete **effective execution envelope** that can affect the sandboxed execution before the injected fault itself is applied.

The principled rule is:

> **If a declared or bound value changes what the Waking can observe, execute, access, produce, or is permitted to do, it participates in the fault locus.**

The canonical envelope must therefore cover all semantically effective execution properties, including where applicable:

- executable/command identity;
- effective payload uid/gid, because numeric credential state can alter permission behavior;
- command arguments;
- working-directory semantics;
- effective non-secret environment values that are part of the declared execution contract;
- exact semantic input/content identities;
- filesystem bindings and their logical paths;
- binding modes such as `read`, `edit`, `create`, `scratch`, and `effect` where they affect the sandbox;
- filesystem visibility/access scopes;
- mapped-item bindings;
- output target definitions;
- structured result/output contract;
- capabilities;
- network-access policy;
- effect permissions;
- resource limits or classes that affect the sandboxed execution contract;
- the pinned Runtime definition the Summon resolves to, and the identity of the Runtime realization the Waking actually executed against;
- declared runtime/tool/model identity where it is part of execution semantics;
- secret/credential identity or version references when they semantically affect execution, without persisting secret material itself;
- any other future declared field that changes the effective sandbox execution environment.

The fault engine should not maintain an unrelated hand-written approximation of execution semantics. The fault-locus representation should reuse or derive from the canonical effective execution-envelope representation used by planning/provenance.

The exact reusable-result fingerprint and the fault-locus digest need not be identical or share a digest namespace, but they must be derived from compatible canonical execution semantics.

### 4.1 A changed Runtime realization is a changed envelope

The Runtime layer separates two facts that this section must keep separate too. A Ritual pins a **Runtime definition**, which is authored and deterministic. A Waking records the successful `RuntimeResolutionResult` whose **realization** it actually executed against, which is physical Waking provenance and may legitimately differ between Wakings when the pinned definition itself permits a mutable source.

Both participate in the fault locus, for the same mechanical reason the rest of this section gives:

> **A changed actual Runtime realization may change the Waking's fault locus, because the userspace the payload executed against is part of the execution envelope.**

This is not a defect in determinism. It is the envelope telling the truth: two Wakings that ran against different executable userspace are not the same semantic fault locus, and a deterministic draw that ignored that difference would be claiming an equivalence GIWRI cannot establish. Where a definition pins an immutable source, later resolutions reproduce the same realization identity or fail, and the locus is stable by construction; where a definition deliberately names a mutable source, the retained variation is the point.

The weak bootstrap realization is the strongest case of this. It has no exact userspace identity, so V1 does not reuse one result across Wakings and cannot assert that two temporally separated ambient host environments were equivalent. A campaign that wants a stable locus across Wakings needs a realization whose identity is strong enough to establish that equivalence, and since Milestone 2.2 one exists: a Runtime declaring an OCI source resolves to a strong realization identified by its exact platform manifest, and a campaign that pins an immutable source therefore has a locus that is stable by construction across every Waking that resolved it. The choice is now the author's rather than the engine's — which is the point of recording strength rather than assuming it.

Since Milestone 2.3 a second strong identity exists, and a campaign may pin its locus with either: a Nix-sourced Runtime resolves to a realization named by its realized output store path. Which provider a campaign pins is the author's choice; that the two never compare equal to each other is not, and a campaign that changed provider changed its envelope.

Two cautions follow from how that identity is built, and both are the identity refusing to overclaim rather than a limitation of the fault engine. A realization identity is the platform manifest's, never an index's, so two hosts of different architectures resolving one authored digest hold **different** loci and the envelope says so. And a mutable source may resolve differently on a later Waking even within one graph instance, so a campaign wanting a fixed locus must pin the source rather than assume the tag held still.

Continuation identity is the contrasting case and is unchanged: `ExecutionContinuationId` names which history the observation belongs to, not what the payload could observe or do. It remains a §5 exclusion, and a Waking resumed under a sibling continuation against the same realization keeps its draw.

---

## 5. Facts excluded from the fault locus

Facts that identify or describe an observation but do not change the sandboxed execution must not perturb fault assignment.

Examples include:

- `GraphInstanceId`;
- `ExecutionContinuationId`;
- historical `ActivationId`;
- historical `WakingId`;
- executor/Servitor identity unless deliberately exposed as part of the execution contract;
- scheduler order;
- worker acquisition order;
- wall-clock start time;
- run title;
- arbitrary tags or annotations;
- experiment/study/control/treatment labels;
- author-facing mnemonics;
- branch/display names;
- unrelated graph nodes or edges;
- unrelated mapped items;
- downstream consumers that do not change the Waking's effective environment.

Consequently:

> **Descriptive metadata must never perturb execution fault assignment.**

and:

> **Changing unrelated graph structure must not perturb the pseudorandom fault assigned to an otherwise unchanged semantic Waking locus.**

Independent graph instances may therefore receive the same injected condition at comparable Waking loci under the same fault configuration and seed.

---

## 6. Retry and revenance are explicit randomization coordinates

Retry and revenance are not incidental scheduler counters. They are semantic coordinates of repeated execution and must participate explicitly in V1 Waking fault derivation.

For one Summon, the fault engine must be able to distinguish:

```text
Activation visit 0 / retry 0
Activation visit 0 / retry 1
Activation visit 0 / retry 2
Activation visit 1 / retry 0
Activation visit 1 / retry 1
Activation visit 2 / retry 0
```

The same seed and unchanged execution envelope must reproduce the same decision for each coordinate across equivalent runs, while different retry/revenance coordinates are independently addressable deterministic draws.

This is required because retries and cyclic recurrence are intended to provide another execution opportunity rather than deterministically replaying the same injected transient condition forever.

For a revenance that resolves by exact substitution, there is no Waking and therefore no Waking-level retry coordinate and no Waking fault decision.

A conceptual fault address is therefore:

```text
fault decision = F(
    root seed,
    PRNG / derivation algorithm version,
    fault-policy revision,
    fault-family domain,
    effective Waking envelope digest,
    revenance coordinate,
    retry coordinate
)
```

The exact function and encoding remain implementation choices until the persistence/digest design is frozen.

---

## 7. No global random stream or graph-order counter

The fault engine must not assign randomness by consuming a mutable global PRNG stream in scheduler, graph, or activation order.

This is invalid V1 behavior:

```text
rng = PRNG(seed)
for waking in scheduler_order:
    inject = rng.next() < probability
```

It is also insufficient to replace scheduler order with a global graph ordinal or global counter. Such counters are unstable when unrelated graph structure is inserted, removed, reordered, or dynamically mapped.

Instead, randomized decisions must support **keyed random access** from stable semantic coordinates.

The architectural requirement is:

> **Fault randomness is addressable, not consumptive.**

Adding an unrelated Summon, changing concurrency, modifying worker speed, or inserting an unrelated mapped item must not renumber or shift random decisions elsewhere in the graph.

The implementation may use a PRF, keyed hash construction, counter-based generator with a semantic key/counter derived independently for each locus, or another mechanism that satisfies the invariants. The architecture does not require a particular cryptographic primitive.

---

## 8. Domain separation

Independent randomized fault families and decision kinds must be domain-separated.

For example, a Waking might eventually have separately addressable decisions for:

```text
fault/waking/process-failure
fault/waking/timeout
fault/waking/network-unavailable
fault/waking/output-corruption
```

Adding a new fault family must not shift the random decisions of existing families.

The fault-family/domain identifier and derivation algorithm/version therefore participate in deterministic fault provenance.

---

## 9. Mapped work

Mapped activation multiplicity must not use mapped ordinal as the sole fault-randomization identity.

If two runtime collection instances contain semantically corresponding mapped items but harmlessly reorder them, an unchanged mapped item's Waking should retain the same deterministic fault assignment under the same campaign seed and policy.

The final construction depends on the separately reopened mapped-item identity design. At minimum:

- a stable mapped semantic binding must participate in the effective Waking envelope;
- collection position may be retained as ordering metadata;
- collection position alone is not sufficient semantic identity;
- duplicate-value occurrences must remain distinguishable according to the final mapped-occurrence identity rules.

Fault injection therefore depends on, but must not prematurely decide, the mapped-item occurrence/key semantics being frozen elsewhere.

---

## 10. Provenance requirements

For every V1 injected Waking fault, authoritative evidence must retain enough information to explain and reproduce the assignment without reconstructing it from unstructured logs.

The durable evidence must preserve or reference:

- fault campaign/configuration identity;
- fault-policy revision;
- fault family/domain;
- root seed;
- PRNG/random-derivation algorithm and version;
- effective Waking execution-envelope digest and its canonicalization/version domain;
- retry coordinate;
- revenance coordinate;
- realized intervention decision/parameters;
- whether the observed failure/outcome was injected or organic;
- the historical Waking to which the intervention was applied.

Secret material itself must not be persisted merely because its identity participates in the effective execution envelope.

The recorded realized decision is authoritative historical evidence. Future GIWRI versions must not need to successfully replay an obsolete PRNG implementation merely to determine what happened historically.

---

## 11. `--why` requirements

For a faulted Waking, `--why` must be able to explain at least:

- that the Waking physically executed;
- which fault campaign and fault family applied;
- whether the intervention decision was injected or organic;
- the retry/revenance coordinates;
- the seed and derivation-policy identity or stable references to them;
- the effective execution-envelope fingerprint used as the semantic locus;
- the realized injected condition.

For a revenant Activation resolved by exact substitution, `--why` must instead explain:

- control recurrence created a new Activation;
- a compatible recorded result satisfied exact reuse;
- no Waking occurred;
- consequently no Waking-scoped fault decision was evaluated.

For a retry, `--why` must explain:

- the prior Waking outcome that left the same Activation unresolved;
- the retry policy that permitted another Waking;
- that retries cannot be resolved by exact substitution;
- the new retry-coordinate intervention decision for the new Waking.

---

# Normative conformance cases

The following cases should become executable fixtures when the fault engine and relevant control features exist. Until then they are architecture tests: an implementation design that cannot represent the expected behavior fails the specification. The broader distinction between representability-only obligations and executable conformance evidence is tracked in [`architecture-test-contract-assessment.md`](architecture-test-contract-assessment.md).

## FI-01 — Deterministic repeat of one Waking locus

**Setup**

- same effective Waking envelope;
- same fault policy revision;
- same fault family;
- same root seed;
- same revenance coordinate;
- same retry coordinate;
- independent GraphInstance identities.

**Requirement**

Both Wakings receive exactly the same deterministic intervention decision and parameters.

Changing run title, arbitrary metadata, GraphInstanceId, executor identity, or wall-clock time must not change the decision.

---

## FI-02 — Concurrency/scheduler invariance

**Setup**

Run the same faulted Ritual twice with different worker counts and forced scheduler interleavings.

**Requirement**

Every semantically corresponding Waking receives the same deterministic intervention decision in both executions.

---

## FI-03 — Unrelated graph insertion invariance

**Setup**

Compare:

```text
A -> B -> C
```

with:

```text
A -> X -> B -> C
```

where `X` does not change B's effective execution envelope.

**Requirement**

B receives the same deterministic fault decision under the same seed/policy/retry/revenance coordinates.

---

## FI-04 — Execution-envelope sensitivity

**Setup**

Run otherwise corresponding Wakings while changing one sandbox-affecting semantic property at a time, such as:

- command argument;
- input content identity;
- filesystem visibility scope;
- network capability;
- output contract;
- the selected Runtime definition;
- the realization identity recorded by the Waking's `RuntimeResolutionResult`;
- relevant runtime identity.

**Requirement**

The canonical Waking-envelope fingerprint changes. The fault engine is permitted and expected to produce a different deterministic draw because this is no longer the same semantic fault locus.

---

## FI-05 — Metadata invariance

**Setup**

Change only non-semantic run metadata such as title, tags, study label, condition label, user-facing mnemonic, or annotations.

**Requirement**

The effective Waking-envelope digest and deterministic fault decision remain unchanged.

---

## FI-06 — Retry always executes and receives a new draw

**Setup**

An Activation's retry-0 Waking receives a retryable injected failure. Retry policy permits another attempt.

**Requirement**

- the Activation remains the same;
- retry-1 creates a new Waking;
- exact substitution is not considered for retry-1;
- retry-1 uses a distinct retry coordinate;
- retry-1's deterministic fault decision is independently addressed from retry-0;
- repeating the whole scenario under the same semantic conditions reproduces both decisions exactly.

---

## FI-07 — Revenance may exact-reuse and therefore has no draw

**Setup**

- Activation A.0 physically executes and records an exact-reusable success;
- bounded control recurrence returns to the same Summon with unchanged effective reusable inputs.

**Requirement**

- recurrence creates new Activation A.1;
- ordinary reuse planning occurs;
- A.1 resolves by exact substitution;
- no Waking is created for A.1;
- no Waking-scoped fault decision exists for A.1;
- provenance records the revenance and reuse resolution separately.

This case directly protects the rule: **retries execute again; revenances revisit.**

---

## FI-08 — Revenance cache miss executes with a new revenance coordinate

**Setup**

Control recurrence returns to a Summon but its effective reusable execution semantics have changed or its policy requires fresh execution.

**Requirement**

- a new Activation is created;
- reuse does not resolve it;
- retry coordinate starts at the initial-attempt value for that Activation;
- a new Waking is created;
- the revenance coordinate differs from the earlier Activation;
- fault derivation uses the new revenance coordinate.

---

## FI-09 — Reuse decision cannot depend on hypothetical fault draw

**Setup**

A revenant/new Activation has a valid exact-reusable result. Under some hypothetical Waking coordinate, the campaign's PRNG would produce an injected failure if physical execution occurred.

**Requirement**

The Activation still resolves by exact substitution. The implementation must not evaluate the hypothetical Waking draw and use it to force execution.

---

## FI-10 — Cache/reuse engine bugs are outside campaign semantics

**Setup**

Run a normal V1 Waking fault campaign against an exact-reusable action.

**Requirement**

The campaign cannot request an erroneous cache miss, corrupt reuse metadata, corrupt CAS state, or otherwise simulate a GIWRI cache/planner implementation bug through the ordinary Waking fault interface.

Such tests belong to GIWRI's own engine test infrastructure.

---

## FI-11 — Fault-family domain separation

**Setup**

Add a new independent fault-family declaration to a campaign without changing the existing family or Waking envelope.

**Requirement**

The random decision for the pre-existing fault family remains unchanged.

---

## FI-12 — Mapped reorder invariance

**Setup**

Two collection results contain the same stable mapped semantic items in different order. The mapped-item identity rules determine that item `K` represents the same semantic binding in both.

**Requirement**

A Waking for item `K`, with otherwise identical execution envelope/retry/revenance coordinates, receives the same fault decision despite the changed ordinal position.

This fixture remains blocked on final mapped occurrence/key semantics for duplicate cases.

---

## FI-13 — Retry/revenance coordinate non-aliasing

**Setup**

Construct Wakings at:

```text
revenance=0 retry=1
revenance=1 retry=0
```

with otherwise identical execution envelope.

**Requirement**

The coordinates have distinct canonical fault addresses. They must never alias merely because both could be described informally as the "second execution" of the Summon.

---

## FI-14 — Historical intervention evidence survives algorithm evolution

**Setup**

Persist a faulted Waking, then inspect/import it with a later implementation that no longer uses the original random-derivation implementation by default.

**Requirement**

The historical record remains self-describing enough to identify the original derivation algorithm/version and the realized injected decision. Historical truth does not depend on rerunning the current PRNG.

---

# Implementation-order consequences

These semantics constrain the implementation even though the full fault engine is later than the minimal execution/reuse skeleton.

Before the fault engine is implemented, the execution model should already make it possible to represent:

1. Activation versus Waking identity;
2. retry coordinate within one Activation;
3. revenance/semantic-visit coordinate across Activations of one Summon;
4. exact substitution resolving an Activation without a Waking;
5. an effective sandbox execution-envelope representation suitable for canonical fingerprinting;
6. fault/intervention provenance attached to a Waking rather than only to a GraphInstance;
7. versioned digest/random-derivation domains.

The fault engine can then be layered onto those established semantics without redefining reuse, retry, or execution identity.

---

# User-facing explanation requirement

Documentation for retries and revenance should not stop at the control-flow distinction.

It should explicitly explain:

> **Retries execute again; revenances revisit.** A retry is another physical attempt of the same unresolved Activation and therefore cannot use exact reuse. A revenance creates a new Activation when cyclic control returns to a Summon; that new Activation undergoes normal reuse planning and may resolve from a compatible cached result without executing.

This distinction is part of the observable product semantics, not merely internal terminology.
